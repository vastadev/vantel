//! Cuanto se guarda y que se limpia. Todo este archivo son cuentas: no lee ni borra nada, asi que se
//! puede probar entero. Quien ejecuta un plan es `almacen`.
//!
//! Reglas que no dependen de la configuracion:
//! - Solo se habla de copias locales: aqui no existe una accion que toque el servidor.
//! - Borradores, fijados, importantes y lo que esta abierto no se limpian nunca.
//! - Lo que el proveedor no puede volver a entregar se deja, salvo permiso expreso.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use super::modelo::{Categoria, DIA};

pub const MB: u64 = 1 << 20;
pub const GB: u64 = 1 << 30;
/// Espacio que siempre se le deja libre a Windows.
pub const RESERVA_DISCO: u64 = GB;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Modo {
    Automatico,
    #[default]
    Recomendado,
    Personalizado,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Bajar {
    /// Nada: ni el texto, hasta que se abra el mensaje.
    Nada,
    #[default]
    Texto,
    /// El texto y los adjuntos que quepan en los limites.
    Todo,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Limpieza {
    Nunca,
    #[default]
    Preguntar,
    Automatica,
}

/// Limites de una carpeta. None = sin limite.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Politica {
    pub max_bytes: Option<u64>,
    pub max_items: Option<u32>,
    /// Dias que se guarda el contenido (texto, diseño o archivo). Pasado ese tiempo queda la ficha del
    /// mensaje en la lista y el contenido se vuelve a pedir al abrirlo.
    pub dias: Option<u32>,
    /// Dias que el mensaje sigue apareciendo en este equipo.
    pub historial: Option<u32>,
    pub max_adjunto: Option<u64>,
    pub bajar: Bajar,
    pub limpieza: Limpieza,
}

/// Un limite aparte para una cuenta, o para una carpeta concreta.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub struct Propia {
    pub cuenta: i64,
    /// None = toda la categoria de esa cuenta.
    pub carpeta: Option<i64>,
    pub categoria: Categoria,
    pub politica: Politica,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Reglas {
    pub modo: Modo,
    pub global: Option<u64>,
    pub general: BTreeMap<Categoria, Politica>,
    pub propias: Vec<Propia>,
    pub espacios: BTreeMap<i64, u64>,
    pub cuentas: BTreeMap<i64, u64>,
    /// Con limite global y varias cuentas, ninguna pasa de este porcentaje.
    pub tope_cuenta: Option<u8>,
    /// La recomendacion ya se acepto o se descarto: no volver a ofrecerla sola.
    pub revisada: bool,
}

impl Default for Reglas {
    fn default() -> Self {
        let mut general: BTreeMap<Categoria, Politica> = Categoria::CON_LIMITE.into_iter().map(|c| (c, Politica::default())).collect();
        // Una copia temporal de ayer no le sirve a nadie (las abiertas o editadas no se tocan).
        general.insert(Categoria::Temporales, Politica { dias: Some(1), limpieza: Limpieza::Automatica, ..Default::default() });
        Reglas { modo: Modo::Recomendado, global: None, general, propias: Vec::new(), espacios: BTreeMap::new(), cuentas: BTreeMap::new(), tope_cuenta: Some(50), revisada: false }
    }
}

/// Que limite comparte un elemento con otros.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Cubo {
    General(Categoria),
    Propia(usize),
}

impl Reglas {
    pub fn cubo(&self, cuenta: i64, carpeta: i64, c: Categoria) -> Cubo {
        let p = |f: Option<i64>| self.propias.iter().position(|p| p.cuenta == cuenta && p.categoria == c && p.carpeta == f);
        p(Some(carpeta)).or_else(|| p(None)).map_or(Cubo::General(c), Cubo::Propia)
    }
    pub fn politica_de(&self, c: Cubo) -> Politica {
        match c {
            Cubo::General(c) => self.general.get(&c).cloned().unwrap_or_default(),
            Cubo::Propia(i) => self.propias[i].politica.clone(),
        }
    }
    pub fn politica(&self, cuenta: i64, carpeta: i64, c: Categoria) -> Politica {
        self.politica_de(self.cubo(cuenta, carpeta, c))
    }
    /// Lo mas que puede ocupar una cuenta: su limite o su parte del total, lo que sea menor.
    pub fn limite_cuenta(&self, id: i64, cuentas: usize) -> Option<u64> {
        let parte = match (self.global, self.tope_cuenta) {
            (Some(g), Some(t)) if cuentas > 1 => Some(g / 100 * t.min(100) as u64),
            _ => None,
        };
        [self.cuentas.get(&id).copied(), parte].into_iter().flatten().min()
    }
    /// Olvida lo que se refiera a cuentas o espacios que ya no existen.
    pub fn depurar(&mut self, cuentas: &[i64], espacios: &[i64]) {
        self.propias.retain(|p| cuentas.contains(&p.cuenta));
        self.cuentas.retain(|c, _| cuentas.contains(c));
        self.espacios.retain(|e, _| espacios.contains(e));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Clase {
    Temporal,
    /// El diseño original de un correo.
    Html,
    /// Un adjunto o una descarga de Mail.
    Archivo,
    /// El texto de un mensaje.
    Texto,
    /// La ficha: quitarla hace que el mensaje deje de aparecer en este equipo.
    Ficha,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Proteccion {
    Borrador,
    Fijado,
    Importante,
    EnUso,
    /// Una copia temporal que la persona edito: puede ser el unico lugar con sus cambios.
    Editado,
}

#[derive(Clone, Debug)]
pub struct Elemento {
    pub id: i64,
    pub clase: Clase,
    /// Mensaje al que pertenece (0 = ninguno).
    pub mensaje: i64,
    pub espacio: i64,
    pub cuenta: i64,
    pub carpeta: i64,
    pub categoria: Categoria,
    pub bytes: u64,
    /// Desde cuando cuenta su antigüedad.
    pub fecha: i64,
    /// Ultima vez que se abrio (0 = nunca).
    pub acceso: i64,
    pub sin_leer: bool,
    pub proteccion: Option<Proteccion>,
    /// El proveedor lo puede volver a entregar.
    pub recuperable: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Razon {
    Antiguedad,
    Historial,
    Cantidad,
    Tamano,
    Cuenta,
    Espacio,
    Global,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// (posicion del elemento, por que).
    pub quitar: Vec<(usize, Razon)>,
    pub bytes: u64,
    /// Cosas que habria tocado limpiar, pero estan protegidas.
    pub protegidos: usize,
    /// Lo mismo, porque el proveedor no las puede volver a entregar.
    pub irrecuperables: usize,
}

pub struct Contexto<'a> {
    pub reglas: &'a Reglas,
    pub ahora: i64,
    /// Solo lo que la persona dejo en limpieza automatica.
    pub automatica: bool,
    pub permitir_irrecuperable: bool,
    pub cuentas: usize,
}

/// Algo que se quiere guardar.
#[derive(Clone, Copy, Debug)]
pub struct Entrante {
    pub espacio: i64,
    pub cuenta: i64,
    pub carpeta: i64,
    pub categoria: Categoria,
    pub bytes: u64,
}

struct Obra<'a> {
    el: &'a [Elemento],
    libre: Vec<bool>,
    fuera: Vec<Option<Razon>>,
    grupo: HashMap<i64, Vec<usize>>,
    vistos_protegidos: std::collections::HashSet<usize>,
    vistos_irrec: std::collections::HashSet<usize>,
    permitir: bool,
}

impl Obra<'_> {
    /// Los que se irian con este: la ficha arrastra todo lo del mensaje.
    fn juntos(&self, i: usize) -> Vec<usize> {
        let e = &self.el[i];
        if e.clase == Clase::Ficha && e.mensaje != 0 { self.grupo[&e.mensaje].clone() } else { vec![i] }
    }
    /// Quita el elemento si se puede. Devuelve lo que se libero.
    fn quitar(&mut self, i: usize, r: Razon) -> u64 {
        if self.fuera[i].is_some() {
            return 0;
        }
        let js = self.juntos(i);
        if js.iter().any(|j| self.fuera[*j].is_none() && !self.libre[*j]) {
            if js.iter().any(|j| self.el[*j].proteccion.is_some()) {
                self.vistos_protegidos.insert(i);
            } else if !self.permitir && js.iter().any(|j| !self.el[*j].recuperable) {
                self.vistos_irrec.insert(i);
            }
            return 0;
        }
        let mut b = 0;
        for j in js {
            if self.fuera[j].is_none() {
                self.fuera[j] = Some(r);
                b += self.el[j].bytes;
            }
        }
        b
    }
    /// Quita de los menos usados a los mas usados hasta que lo que queda quepa en `max`.
    fn recortar(&mut self, idx: &mut [usize], extra: u64, max: u64, r: Razon) {
        let queda = |o: &Self, idx: &[usize]| idx.iter().filter(|i| o.fuera[**i].is_none()).map(|i| o.el[*i].bytes).sum::<u64>() + extra;
        let mut q = queda(self, idx);
        if q <= max {
            return;
        }
        idx.sort_by_key(|i| orden(&self.el[*i]));
        for i in idx.iter() {
            if q <= max {
                break;
            }
            if self.quitar(*i, r) > 0 {
                // Una ficha puede arrastrar cosas de otra categoria, que no cuentan aqui.
                q = if self.el[*i].clase == Clase::Ficha { queda(self, idx) } else { q - self.el[*i].bytes };
            }
        }
    }
}

/// Que se va primero: lo que menos cuesta volver a tener y hace mas que no se usa.
fn orden(e: &Elemento) -> (u8, bool, i64, i64) {
    let clase = match (e.clase, e.categoria) {
        (Clase::Temporal, _) => 0,
        (Clase::Html, _) => 1,
        (Clase::Archivo, Categoria::Descargas) => 4,
        (Clase::Archivo, _) => 2,
        (Clase::Texto, _) => 3,
        (Clase::Ficha, _) => 5,
    };
    (clase, e.sin_leer, if e.acceso > 0 { e.acceso } else { e.fecha }, e.id)
}

/// Decide que quitar para cumplir los limites. `entra` reserva lugar para algo que esta por llegar.
pub fn planificar(el: &[Elemento], c: &Contexto, entra: Option<&Entrante>) -> Plan {
    let cubos: Vec<Cubo> = el.iter().map(|e| c.reglas.cubo(e.cuenta, e.carpeta, e.categoria)).collect();
    let mut pol: HashMap<Cubo, Politica> = HashMap::new();
    for k in &cubos {
        pol.entry(*k).or_insert_with(|| c.reglas.politica_de(*k));
    }
    let libre = el.iter().zip(&cubos).map(|(e, k)| e.proteccion.is_none() && e.categoria != Categoria::Borradores && (e.recuperable || c.permitir_irrecuperable) && (!c.automatica || pol[k].limpieza == Limpieza::Automatica)).collect();
    let mut grupo: HashMap<i64, Vec<usize>> = HashMap::new();
    for (i, e) in el.iter().enumerate().filter(|x| x.1.mensaje != 0) {
        grupo.entry(e.mensaje).or_default().push(i);
    }
    let mut o = Obra { el, libre, fuera: vec![None; el.len()], grupo, vistos_protegidos: Default::default(), vistos_irrec: Default::default(), permitir: c.permitir_irrecuperable };

    // 1. Lo que cumplio su plazo.
    for (i, e) in el.iter().enumerate() {
        let p = &pol[&cubos[i]];
        let edad = c.ahora - e.fecha;
        let (dias, r) = match e.clase {
            Clase::Ficha => (p.historial, Razon::Historial),
            _ => (p.dias, Razon::Antiguedad),
        };
        if dias.is_some_and(|d| edad > d as i64 * DIA) {
            o.quitar(i, r);
        }
    }
    // 2. Cantidad y tamaño de cada carpeta.
    let mut por_cubo: BTreeMap<Cubo, Vec<usize>> = BTreeMap::new();
    for (i, k) in cubos.iter().enumerate() {
        por_cubo.entry(*k).or_default().push(i);
    }
    let cubo_entra = entra.map(|e| c.reglas.cubo(e.cuenta, e.carpeta, e.categoria));
    for (k, idx) in por_cubo.iter_mut() {
        let p = &pol[k];
        if let Some(m) = p.max_items {
            // En las carpetas de mensajes se cuentan mensajes; en las demas, archivos.
            let hay_fichas = idx.iter().any(|i| el[*i].clase == Clase::Ficha);
            let mut v: Vec<usize> = idx.iter().copied().filter(|i| o.fuera[*i].is_none() && (!hay_fichas || el[*i].clase == Clase::Ficha)).collect();
            let mut sobran = (v.len() + (cubo_entra == Some(*k)) as usize).saturating_sub(m as usize);
            v.sort_by_key(|i| orden(&el[*i]));
            for i in v {
                if sobran == 0 {
                    break;
                }
                // Puede medir cero bytes: lo que importa es si salio.
                o.quitar(i, Razon::Cantidad);
                sobran -= o.fuera[i].is_some() as usize;
            }
        }
        if let Some(m) = p.max_bytes {
            o.recortar(idx, entra.filter(|_| cubo_entra == Some(*k)).map_or(0, |e| e.bytes), m, Razon::Tamano);
        }
    }
    // 3. Cada cuenta, cada espacio de trabajo y el total.
    let grupos = |f: &dyn Fn(&Elemento) -> i64| {
        let mut m: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
        for (i, e) in el.iter().enumerate() {
            m.entry(f(e)).or_default().push(i);
        }
        m
    };
    for (id, mut idx) in grupos(&|e| e.cuenta) {
        if let Some(m) = c.reglas.limite_cuenta(id, c.cuentas).filter(|_| id != 0) {
            o.recortar(&mut idx, entra.filter(|e| e.cuenta == id).map_or(0, |e| e.bytes), m, Razon::Cuenta);
        }
    }
    for (id, mut idx) in grupos(&|e| e.espacio) {
        if let Some(m) = c.reglas.espacios.get(&id) {
            o.recortar(&mut idx, entra.filter(|e| e.espacio == id).map_or(0, |e| e.bytes), *m, Razon::Espacio);
        }
    }
    if let Some(m) = c.reglas.global {
        let mut idx: Vec<usize> = (0..el.len()).collect();
        o.recortar(&mut idx, entra.map_or(0, |e| e.bytes), m, Razon::Global);
    }
    let quitar: Vec<(usize, Razon)> = o.fuera.iter().enumerate().filter_map(|(i, r)| r.map(|r| (i, r))).collect();
    Plan { bytes: quitar.iter().map(|q| el[q.0].bytes).sum(), quitar, protegidos: o.vistos_protegidos.len(), irrecuperables: o.vistos_irrec.len() }
}

/// Lo que ocupa una carpeta de una cuenta.
#[derive(Clone, Debug, PartialEq)]
pub struct Uso {
    pub espacio: i64,
    pub cuenta: i64,
    pub carpeta: i64,
    pub categoria: Categoria,
    pub bytes: u64,
    pub items: u32,
}

pub fn suma(u: &[Uso], f: impl Fn(&Uso) -> bool) -> u64 {
    u.iter().filter(|u| f(u)).map(|u| u.bytes).sum()
}

/// Por que no se guarda algo.
#[derive(Clone, Debug, PartialEq)]
pub enum Rechazo {
    Adjunto { max: u64 },
    Cantidad { categoria: Categoria, max: u32 },
    Carpeta { categoria: Categoria, max: u64, usado: u64 },
    Cuenta { max: u64, usado: u64 },
    Espacio { max: u64, usado: u64 },
    Global { max: u64, usado: u64 },
    Disco { libre: u64 },
}

/// ¿Se puede guardar sin pasar ningun limite?
pub fn cabe(e: &Entrante, usos: &[Uso], r: &Reglas, cuentas: usize, disco_libre: u64) -> Result<(), Rechazo> {
    let cubo = r.cubo(e.cuenta, e.carpeta, e.categoria);
    let p = r.politica_de(cubo);
    if let Some(max) = p.max_adjunto.filter(|m| e.bytes > *m) {
        return Err(Rechazo::Adjunto { max });
    }
    if disco_libre < e.bytes.saturating_add(RESERVA_DISCO) {
        return Err(Rechazo::Disco { libre: disco_libre });
    }
    let del_cubo = |u: &Uso| r.cubo(u.cuenta, u.carpeta, u.categoria) == cubo;
    if let Some(max) = p.max_items {
        if usos.iter().filter(|u| del_cubo(u)).map(|u| u.items).sum::<u32>() >= max {
            return Err(Rechazo::Cantidad { categoria: e.categoria, max });
        }
    }
    let pasa = |max: Option<u64>, usado: u64| max.filter(|m| usado.saturating_add(e.bytes) > *m).map(|max| (max, usado));
    if let Some((max, usado)) = pasa(p.max_bytes, suma(usos, del_cubo)) {
        return Err(Rechazo::Carpeta { categoria: e.categoria, max, usado });
    }
    if let Some((max, usado)) = pasa(r.limite_cuenta(e.cuenta, cuentas), suma(usos, |u| u.cuenta == e.cuenta)) {
        return Err(Rechazo::Cuenta { max, usado });
    }
    if let Some((max, usado)) = pasa(r.espacios.get(&e.espacio).copied(), suma(usos, |u| u.espacio == e.espacio)) {
        return Err(Rechazo::Espacio { max, usado });
    }
    if let Some((max, usado)) = pasa(r.global, suma(usos, |_| true)) {
        return Err(Rechazo::Global { max, usado });
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Nivel {
    Normal,
    Ochenta,
    Noventa,
    Lleno,
}

pub fn nivel(usado: u64, max: Option<u64>) -> Nivel {
    match max {
        None => Nivel::Normal,
        Some(m) => match usado as f64 / m.max(1) as f64 {
            p if p >= 1.0 => Nivel::Lleno,
            p if p >= 0.9 => Nivel::Noventa,
            p if p >= 0.8 => Nivel::Ochenta,
            _ => Nivel::Normal,
        },
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const HOY: i64 = 1_800_000_000;

    fn el(id: i64, clase: Clase, cat: Categoria, bytes: u64, dias: i64) -> Elemento {
        Elemento { id, clase, mensaje: if clase == Clase::Temporal { 0 } else { id }, espacio: 1, cuenta: 1, carpeta: 1, categoria: cat, bytes, fecha: HOY - dias * DIA, acceso: 0, sin_leer: false, proteccion: None, recuperable: true }
    }
    fn reglas(cat: Categoria, p: Politica) -> Reglas {
        let mut r = Reglas::default();
        r.general.insert(cat, p);
        r
    }
    fn plan(e: &[Elemento], r: &Reglas) -> Plan {
        planificar(e, &Contexto { reglas: r, ahora: HOY, automatica: false, permitir_irrecuperable: false, cuentas: 2 }, None)
    }
    fn ids(e: &[Elemento], p: &Plan) -> Vec<i64> {
        p.quitar.iter().map(|q| e[q.0].id).collect()
    }

    #[test]
    fn sin_limites_no_se_toca_nada() {
        let e = [el(1, Clase::Texto, Categoria::Entrada, GB, 4000), el(2, Clase::Archivo, Categoria::Adjuntos, 9 * GB, 4000)];
        assert_eq!(plan(&e, &Reglas::default()), Plan::default());
    }

    #[test]
    fn antiguedad_quita_contenido_y_deja_la_ficha() {
        let e = [el(1, Clase::Texto, Categoria::Entrada, 10, 200), el(1, Clase::Ficha, Categoria::Entrada, 1, 200), el(2, Clase::Texto, Categoria::Entrada, 10, 179)];
        let r = reglas(Categoria::Entrada, Politica { dias: Some(180), ..Default::default() });
        assert_eq!(plan(&e, &r).quitar, vec![(0, Razon::Antiguedad)]);
        // Con plazo de historial se va el mensaje completo, con sus adjuntos.
        let e = [el(1, Clase::Ficha, Categoria::Entrada, 1, 200), el(1, Clase::Archivo, Categoria::Adjuntos, 50, 200)];
        let p = plan(&e, &reglas(Categoria::Entrada, Politica { historial: Some(180), ..Default::default() }));
        assert_eq!((p.quitar.len(), p.bytes), (2, 51));
    }

    #[test]
    fn protecciones() {
        for pr in [Proteccion::Borrador, Proteccion::Fijado, Proteccion::Importante, Proteccion::EnUso, Proteccion::Editado] {
            let mut e = el(1, Clase::Texto, Categoria::Entrada, 100, 999);
            e.proteccion = Some(pr);
            let mut r = reglas(Categoria::Entrada, Politica { dias: Some(1), max_bytes: Some(0), max_items: Some(0), historial: Some(1), limpieza: Limpieza::Automatica, ..Default::default() });
            r.global = Some(0);
            let p = plan(&[e], &r);
            assert!(p.quitar.is_empty() && p.protegidos == 1, "{pr:?}");
        }
        // Un borrador tampoco sale por su categoria, aunque nadie lo haya marcado.
        let mut r = Reglas::default();
        r.global = Some(0);
        r.general.insert(Categoria::Borradores, Politica { dias: Some(1), ..Default::default() });
        assert!(plan(&[el(1, Clase::Texto, Categoria::Borradores, 5, 99)], &r).quitar.is_empty());
        // Un adjunto abierto salva al mensaje entero.
        let mut a = el(1, Clase::Archivo, Categoria::Adjuntos, 5, 99);
        a.proteccion = Some(Proteccion::EnUso);
        let e = [el(1, Clase::Ficha, Categoria::Entrada, 1, 99), a];
        assert!(plan(&e, &reglas(Categoria::Entrada, Politica { historial: Some(7), ..Default::default() })).quitar.is_empty());
    }

    #[test]
    fn lo_irrecuperable_pide_permiso() {
        let mut e = el(1, Clase::Ficha, Categoria::Archivados, 10, 99);
        e.recuperable = false;
        let r = reglas(Categoria::Archivados, Politica { historial: Some(30), ..Default::default() });
        let p = plan(std::slice::from_ref(&e), &r);
        assert_eq!((p.quitar.len(), p.irrecuperables), (0, 1));
        let c = Contexto { reglas: &r, ahora: HOY, automatica: false, permitir_irrecuperable: true, cuentas: 1 };
        assert_eq!(planificar(&[e], &c, None).quitar.len(), 1);
    }

    #[test]
    fn menos_usado_primero() {
        let mut e = [el(1, Clase::Archivo, Categoria::Adjuntos, 100, 50), el(2, Clase::Archivo, Categoria::Adjuntos, 100, 10), el(3, Clase::Archivo, Categoria::Adjuntos, 100, 30)];
        e[0].acceso = HOY - DIA; // el mas viejo, pero recien abierto
        let r = reglas(Categoria::Adjuntos, Politica { max_bytes: Some(200), ..Default::default() });
        assert_eq!(ids(&e, &plan(&e, &r)), [3]);
        let r = reglas(Categoria::Adjuntos, Politica { max_items: Some(1), ..Default::default() });
        assert_eq!(ids(&e, &plan(&e, &r)), [2, 3]);
        // Lo no leido se va despues de lo leido.
        let mut e = [el(1, Clase::Texto, Categoria::Entrada, 100, 50), el(2, Clase::Texto, Categoria::Entrada, 100, 10)];
        e[0].sin_leer = true;
        assert_eq!(ids(&e, &plan(&e, &reglas(Categoria::Entrada, Politica { max_bytes: Some(100), ..Default::default() }))), [2]);
    }

    #[test]
    fn una_cuenta_no_se_come_todo() {
        let mut v: Vec<Elemento> = (1..=9).map(|i| el(i, Clase::Archivo, Categoria::Adjuntos, 10, i)).collect();
        v[8].cuenta = 2;
        let mut r = Reglas { global: Some(100), tope_cuenta: Some(50), ..Default::default() };
        let p = plan(&v, &r);
        assert!(p.quitar.iter().all(|q| v[q.0].cuenta == 1 && q.1 == Razon::Cuenta));
        assert_eq!(p.bytes, 30);
        // Cada espacio de trabajo con lo suyo, y un limite propio por cuenta.
        r = Reglas::default();
        v[8].espacio = 2;
        r.espacios.insert(2, 0);
        assert_eq!(ids(&v, &plan(&v, &r)), [9]);
        r = Reglas::default();
        r.cuentas.insert(1, 20);
        assert_eq!(plan(&v, &r).bytes, 60);
    }

    #[test]
    fn limite_propio_de_una_carpeta() {
        let mut e = [el(1, Clase::Texto, Categoria::Personalizadas, 10, 100), el(2, Clase::Texto, Categoria::Personalizadas, 10, 100)];
        e[1].carpeta = 7;
        let mut r = reglas(Categoria::Personalizadas, Politica { dias: Some(30), ..Default::default() });
        r.propias.push(Propia { cuenta: 1, carpeta: Some(7), categoria: Categoria::Personalizadas, politica: Politica::default() });
        assert_eq!(ids(&e, &plan(&e, &r)), [1]);
        r.depurar(&[2], &[1]);
        assert!(r.propias.is_empty());
    }

    #[test]
    fn automatica_respeta_la_eleccion() {
        let e = [el(1, Clase::Texto, Categoria::Entrada, 10, 99), el(2, Clase::Texto, Categoria::Enviados, 10, 99), el(3, Clase::Texto, Categoria::Archivados, 10, 99)];
        let mut r = Reglas::default();
        for (c, l) in [(Categoria::Entrada, Limpieza::Automatica), (Categoria::Enviados, Limpieza::Preguntar), (Categoria::Archivados, Limpieza::Nunca)] {
            r.general.insert(c, Politica { dias: Some(30), limpieza: l, ..Default::default() });
        }
        let c = Contexto { reglas: &r, ahora: HOY, automatica: true, permitir_irrecuperable: false, cuentas: 1 };
        assert_eq!(ids(&e, &planificar(&e, &c, None)), [1]);
    }

    #[test]
    fn hacer_lugar_y_rechazar() {
        let e = [el(1, Clase::Archivo, Categoria::Adjuntos, 60, 9), el(2, Clase::Archivo, Categoria::Adjuntos, 30, 1)];
        let mut r = reglas(Categoria::Adjuntos, Politica { max_bytes: Some(100), max_adjunto: Some(80), ..Default::default() });
        let n = Entrante { espacio: 1, cuenta: 1, carpeta: 1, categoria: Categoria::Adjuntos, bytes: 50 };
        let c = Contexto { reglas: &r, ahora: HOY, automatica: false, permitir_irrecuperable: false, cuentas: 1 };
        assert_eq!(ids(&e, &planificar(&e, &c, Some(&n))), [1]);
        let usos = [Uso { espacio: 1, cuenta: 1, carpeta: 1, categoria: Categoria::Adjuntos, bytes: 90, items: 2 }];
        assert_eq!(cabe(&n, &usos, &r, 1, 99 * GB), Err(Rechazo::Carpeta { categoria: Categoria::Adjuntos, max: 100, usado: 90 }));
        assert_eq!(cabe(&Entrante { bytes: 81, ..n }, &[], &r, 1, 99 * GB), Err(Rechazo::Adjunto { max: 80 }));
        assert_eq!(cabe(&n, &[], &r, 1, GB), Err(Rechazo::Disco { libre: GB }));
        assert_eq!(cabe(&n, &[], &r, 1, 99 * GB), Ok(()));
        r = Reglas { global: Some(100), ..Default::default() };
        assert_eq!(cabe(&n, &usos, &r, 1, 99 * GB), Err(Rechazo::Global { max: 100, usado: 90 }));
        assert_eq!(cabe(&Entrante { cuenta: 2, bytes: 51, ..n }, &[], &r, 2, 99 * GB), Err(Rechazo::Cuenta { max: 50, usado: 0 }));
    }

    #[test]
    fn alertas() {
        assert_eq!([0, 79, 80, 90, 100, 130].map(|u| nivel(u, Some(100))), [Nivel::Normal, Nivel::Normal, Nivel::Ochenta, Nivel::Noventa, Nivel::Lleno, Nivel::Lleno]);
        assert_eq!(nivel(u64::MAX, None), Nivel::Normal);
    }

    #[test]
    fn muchas_cuentas_rapido() {
        let v: Vec<Elemento> = (0..120_000).map(|i| Elemento { cuenta: i % 60 + 1, espacio: i % 4 + 1, ..el(i + 1, if i % 3 == 0 { Clase::Ficha } else { Clase::Texto }, Categoria::Entrada, 5000, i % 700) }).collect();
        let mut r = reglas(Categoria::Entrada, Politica { max_bytes: Some(100 * MB), dias: Some(365), max_items: Some(10_000), ..Default::default() });
        r.global = Some(50 * MB);
        let t = std::time::Instant::now();
        let p = plan(&v, &r);
        assert!(suma_resta(&v, &p) <= 50 * MB);
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }
    fn suma_resta(v: &[Elemento], p: &Plan) -> u64 {
        v.iter().map(|e| e.bytes).sum::<u64>() - p.bytes
    }
}

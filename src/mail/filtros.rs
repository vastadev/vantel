//! Reglas que ordenan el correo al llegar. Son de este equipo: se aplican cuando Mail recibe el mensaje.
//! Las que la persona tenga en la pagina de su proveedor siguen funcionando aparte y Mail no las toca.

use serde::{Deserialize, Serialize};

use super::modelo::*;
use crate::i18n::tr;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Campo {
    #[default]
    Remitente,
    Destinatario,
    Asunto,
    Contenido,
    Archivo,
    /// En kilobytes.
    Tamano,
    Adjuntos,
    /// Dias desde que se envio.
    Antiguedad,
    Importante,
}

impl Campo {
    pub const TODOS: [Campo; 9] = [Campo::Remitente, Campo::Destinatario, Campo::Asunto, Campo::Contenido, Campo::Archivo, Campo::Tamano, Campo::Adjuntos, Campo::Antiguedad, Campo::Importante];
    pub fn nombre(self) -> &'static str {
        match self {
            Campo::Remitente => tr("Remitente"),
            Campo::Destinatario => tr("Destinatario"),
            Campo::Asunto => tr("Asunto"),
            Campo::Contenido => tr("Contenido"),
            Campo::Archivo => tr("Nombre de un adjunto"),
            Campo::Tamano => tr("Tamaño (KB)"),
            Campo::Adjuntos => tr("Tiene adjuntos"),
            Campo::Antiguedad => tr("Antigüedad (días)"),
            Campo::Importante => tr("Es importante"),
        }
    }
    /// Que comparaciones tienen sentido.
    pub fn modos(self) -> &'static [Modo] {
        match self {
            Campo::Tamano | Campo::Antiguedad => &[Modo::Mayor, Modo::Menor],
            Campo::Adjuntos | Campo::Importante => &[Modo::Si, Modo::No],
            _ => &[Modo::Contiene, Modo::NoContiene, Modo::Es, Modo::Empieza, Modo::Termina],
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Modo {
    #[default]
    Contiene,
    NoContiene,
    Es,
    Empieza,
    Termina,
    Mayor,
    Menor,
    Si,
    No,
}

impl Modo {
    pub fn nombre(self) -> &'static str {
        match self {
            Modo::Contiene => tr("contiene"),
            Modo::NoContiene => tr("no contiene"),
            Modo::Es => tr("es igual a"),
            Modo::Empieza => tr("empieza con"),
            Modo::Termina => tr("termina con"),
            Modo::Mayor => tr("mayor que"),
            Modo::Menor => tr("menor que"),
            Modo::Si => tr("Sí"),
            Modo::No => tr("No"),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Condicion {
    pub campo: Campo,
    pub modo: Modo,
    pub valor: String,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
pub enum Accion {
    Leido,
    Importante,
    Fijar,
    Pendiente,
    Archivar,
    Papelera,
    Spam,
    /// Nombre de la carpeta: cada cuenta tiene la suya.
    Mover(String),
    Etiqueta(String),
    /// Que no aparezca aviso de Windows.
    Callar,
}

impl Accion {
    pub fn todas() -> Vec<Accion> {
        vec![Accion::Mover(String::new()), Accion::Etiqueta(String::new()), Accion::Archivar, Accion::Leido, Accion::Importante, Accion::Fijar, Accion::Pendiente, Accion::Papelera, Accion::Spam, Accion::Callar]
    }
    pub fn nombre(&self) -> &'static str {
        match self {
            Accion::Leido => tr("Marcar como leído"),
            Accion::Importante => tr("Marcar como importante"),
            Accion::Fijar => tr("Fijar en este equipo"),
            Accion::Pendiente => tr("Marcar como pendiente"),
            Accion::Archivar => tr("Archivar"),
            Accion::Papelera => tr("Mover a la papelera"),
            Accion::Spam => tr("Marcar como spam"),
            Accion::Mover(_) => tr("Mover a la carpeta"),
            Accion::Etiqueta(_) => tr("Poner la etiqueta"),
            Accion::Callar => tr("No avisar"),
        }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Regla {
    #[serde(skip)]
    pub id: i64,
    pub nombre: String,
    pub activa: bool,
    /// 0 = todas las cuentas.
    pub cuenta: i64,
    /// Basta con una condicion (y no todas).
    pub alguna: bool,
    pub condiciones: Vec<Condicion>,
    pub acciones: Vec<Accion>,
    /// Si se cumple, las reglas de mas abajo no se miran.
    pub ultima: bool,
}

impl Regla {
    /// ¿Necesita el texto del correo? (hay que bajarlo antes de decidir).
    pub fn mira_texto(&self) -> bool {
        self.activa && self.condiciones.iter().any(|c| c.campo == Campo::Contenido)
    }
    pub fn completa(&self) -> bool {
        !self.nombre.trim().is_empty()
            && !self.condiciones.is_empty()
            && !self.acciones.is_empty()
            && self.condiciones.iter().all(|c| matches!(c.modo, Modo::Si | Modo::No) || !c.valor.trim().is_empty())
            && self.acciones.iter().all(|a| !matches!(a, Accion::Mover(t) | Accion::Etiqueta(t) if t.trim().is_empty()))
    }
    pub fn calza(&self, m: &Mensaje) -> bool {
        if !self.activa || self.condiciones.is_empty() || (self.cuenta != 0 && self.cuenta != m.cuenta) {
            return false;
        }
        if self.alguna { self.condiciones.iter().any(|c| c.calza(m)) } else { self.condiciones.iter().all(|c| c.calza(m)) }
    }
}

impl Condicion {
    fn calza(&self, m: &Mensaje) -> bool {
        let textos: Vec<String> = match self.campo {
            Campo::Remitente => vec![m.de_nombre.clone(), m.de_dir.clone()],
            Campo::Destinatario => super::mime::direcciones(&format!("{}, {}, {}", m.para, m.cc, m.cco)).into_iter().flat_map(|d| [d.0, d.1]).collect(),
            Campo::Asunto => vec![m.asunto.clone()],
            Campo::Contenido => vec![m.texto.clone().unwrap_or_default()],
            Campo::Archivo => m.adjuntos.iter().filter(|a| a.cid.is_empty()).map(|a| a.nombre.clone()).collect(),
            Campo::Tamano => return self.numero((m.tam / 1024) as i64),
            Campo::Antiguedad => return self.numero((ahora() - m.fecha) / DIA),
            Campo::Adjuntos => return m.adjuntos.iter().any(|a| a.cid.is_empty()) == (self.modo == Modo::Si),
            Campo::Importante => return m.importante == (self.modo == Modo::Si),
        };
        let v = self.valor.trim().to_lowercase();
        let t = textos.iter().map(|t| t.trim().to_lowercase()).collect::<Vec<_>>();
        match self.modo {
            Modo::NoContiene => !t.iter().any(|t| t.contains(&v)),
            Modo::Es => t.contains(&v),
            Modo::Empieza => t.iter().any(|t| t.starts_with(&v)),
            Modo::Termina => t.iter().any(|t| t.ends_with(&v)),
            _ => t.iter().any(|t| t.contains(&v)),
        }
    }
    fn numero(&self, n: i64) -> bool {
        self.valor.trim().parse::<i64>().is_ok_and(|v| if self.modo == Modo::Menor { n < v } else { n > v })
    }
}

/// Lo que hay que hacer con un mensaje, en orden y sin repetir.
pub fn decidir(reglas: &[Regla], m: &Mensaje) -> Vec<Accion> {
    let mut v: Vec<Accion> = Vec::new();
    for r in reglas.iter().filter(|r| r.calza(m)) {
        for a in &r.acciones {
            // Un mensaje va a un solo lugar: manda la primera regla que lo mueva.
            let mueve = |a: &Accion| matches!(a, Accion::Mover(_) | Accion::Archivar | Accion::Papelera | Accion::Spam);
            if !v.contains(a) && !(mueve(a) && v.iter().any(mueve)) {
                v.push(a.clone());
            }
        }
        if r.ultima {
            break;
        }
    }
    v
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn condiciones_combinadas() {
        let c = |campo, modo, v: &str| Condicion { campo, modo, valor: v.into() };
        let m = Mensaje { cuenta: 1, de_nombre: "Tienda".into(), de_dir: "ventas@tienda.cl".into(), asunto: "Tu BOLETA".into(), para: "Ana <ana@x.cl>".into(), tam: 3000 * 1024, fecha: ahora(), ..Default::default() };
        let r = |alguna, v: Vec<Condicion>| Regla { nombre: "x".into(), activa: true, alguna, condiciones: v, acciones: vec![Accion::Leido], ..Default::default() };
        assert!(r(false, vec![c(Campo::Remitente, Modo::Termina, "@tienda.cl"), c(Campo::Asunto, Modo::Contiene, "boleta"), c(Campo::Tamano, Modo::Mayor, "2000")]).calza(&m));
        assert!(!r(false, vec![c(Campo::Remitente, Modo::Contiene, "tienda"), c(Campo::Adjuntos, Modo::Si, "")]).calza(&m));
        assert!(r(true, vec![c(Campo::Adjuntos, Modo::Si, ""), c(Campo::Destinatario, Modo::Es, "ana@x.cl")]).calza(&m));
        assert!(!r(true, vec![c(Campo::Tamano, Modo::Menor, "no es numero")]).calza(&m));
        assert!(!Regla { cuenta: 2, ..r(true, vec![c(Campo::Asunto, Modo::Contiene, "boleta")]) }.calza(&m));
        // Solo se mueve una vez, y «ultima» corta.
        let a = Regla { acciones: vec![Accion::Archivar, Accion::Leido], ..r(false, vec![c(Campo::Asunto, Modo::Contiene, "boleta")]) };
        let b = Regla { acciones: vec![Accion::Papelera, Accion::Importante], ..a.clone() };
        assert_eq!(decidir(&[a.clone(), b.clone()], &m), [Accion::Archivar, Accion::Leido, Accion::Importante]);
        assert_eq!(decidir(&[Regla { ultima: true, ..a }, b], &m), [Accion::Archivar, Accion::Leido]);
    }
}

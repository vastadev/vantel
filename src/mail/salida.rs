//! Enviar, programar y guardar borradores en el servidor.
//!
//! Un correo nunca sale dos veces. Al pedir el envio queda armado en un archivo, con su Message-ID fijo;
//! quien lo va a mandar lo reserva en la base con una sola orden, y solo se reintenta si es seguro que no
//! salio. Si la conexion se corto justo despues de entregarlo, queda «en duda»: se busca en Enviados por
//! su Message-ID y, si no se puede saber, decide la persona.

use super::modelo::*;
use super::motor::{entrada, Como, Motor, Orden};
use super::red::Res;
use super::smtp::{self, Fallo};
use super::{mime, smtp::direccion_valida};
use crate::i18n::{fmt, tr};

/// Parte de `Borrador::adjuntos` que apunta a un adjunto de otro mensaje: (id, nombre, tamaño).
pub fn de_mensaje(t: &str) -> Option<(i64, &str, u64)> {
    let mut p = t.strip_prefix("adj:")?.splitn(3, '|');
    let id = p.next()?.parse().ok()?;
    let tam = p.next()?.parse().ok()?;
    Some((id, p.next()?, tam))
}
pub fn a_mensaje(a: &Adjunto) -> String {
    format!("adj:{}|{}|{}", a.id, a.tam, a.nombre)
}

impl Motor {
    /// Junta los archivos, las imagenes de la cita y la firma, y arma el correo.
    fn armar(&self, c: &Cuenta, b: &Borrador, fecha: i64, oculta: bool) -> Res<Vec<u8>> {
        let firma = self.al().firmas().into_iter().find(|f| f.id == b.firma);
        let mut piezas = Vec::new();
        for a in &b.adjuntos {
            piezas.push(match de_mensaje(a) {
                Some((id, ..)) => {
                    // El adjunto puede ser de un mensaje de otra cuenta.
                    let duena = {
                        let al = self.al();
                        al.adjunto(id).and_then(|a| al.mensaje(a.mensaje)).and_then(|m| al.cuenta(m.cuenta)).unwrap_or_else(|| c.clone())
                    };
                    let (a, datos) = self.bytes_adjunto(&duena, id, &Como::Guardar)?;
                    mime::Pieza { nombre: a.nombre, tipo: if a.tipo.is_empty() { "application/octet-stream".into() } else { a.tipo }, cid: String::new(), datos }
                }
                None => mime::pieza_de_archivo(a)?,
            });
        }
        if let Some(f) = firma.as_ref().filter(|f| !f.imagen.is_empty()) {
            piezas.push(mime::Pieza { nombre: String::new(), tipo: tipo_imagen(&f.imagen).into(), cid: mime::CID_FIRMA.into(), datos: f.imagen.clone() });
        }
        let usadas = super::html::incrustadas(&b.cita);
        if !usadas.is_empty() {
            let m = self.al().mensaje(b.cita_de);
            for a in m.iter().flat_map(|m| &m.adjuntos).filter(|a| !a.cid.is_empty() && usadas.contains(&a.cid)) {
                let duena = m.as_ref().and_then(|m| self.al().cuenta(m.cuenta)).unwrap_or_else(|| c.clone());
                // Si una imagen de la cita ya no se puede traer, el correo sale igual.
                if let Ok((a, datos)) = self.bytes_adjunto(&duena, a.id, &Como::Guardar) {
                    piezas.push(mime::Pieza { nombre: String::new(), tipo: a.tipo, cid: a.cid, datos });
                }
            }
        }
        let total: usize = piezas.iter().map(|p| p.datos.len()).sum();
        if total > 100 << 20 {
            return Err(tr("Los adjuntos suman más de 100 MB: ningún proveedor los acepta por correo.").into());
        }
        mime::armar(b, &c.nombre, &c.direccion, firma.as_ref(), piezas, fecha, oculta)
    }

    pub(super) fn programar(&self, c: &Cuenta, id: i64, cuando: i64) -> Res<()> {
        if !self.al().sigue_pedido(id) {
            return Ok(());
        }
        let Some(b) = self.al().borrador(id) else { return Ok(()) };
        let r = mime::destinatarios(&b).and_then(|_| self.armar(c, &b, cuando, false)).and_then(|m| self.al().programar(id, &m, cuando));
        if let Err(e) = &r {
            self.al().envio_fallido(id, Salida::Borrador, e);
        }
        self.pedir(0, Orden::Tareas);
        r
    }

    pub(super) fn enviar(&self, c: &Cuenta, id: i64) -> Res<()> {
        if !self.al().tomar_envio(id) {
            return Ok(());
        }
        let Some(b) = self.al().borrador(id) else { return Ok(()) };
        let sobre = self.al().sobre(id);
        let r = std::fs::read(sobre).map_err(|_| Fallo::Definitivo(tr("Se perdió la copia preparada de este correo. Revísalo y envíalo de nuevo.").into())).and_then(|m| self.despachar_uno(c, &b, &m).map(|_| m));
        match r {
            Ok(correo) => {
                self.enviado(c, &b, Some(&correo));
                Ok(())
            }
            Err(f) => {
                let (estado, t) = match &f {
                    // Despues de muchos intentos deja de insistir y vuelve a borradores.
                    Fallo::Pasajero(t) if b.intentos < 30 => (Salida::EnCola, t),
                    Fallo::Pasajero(t) | Fallo::Definitivo(t) => (Salida::Borrador, t),
                    Fallo::Incierto(t) => (Salida::Incierto, t),
                };
                self.al().envio_fallido(id, estado, t);
                self.pedir(0, Orden::Tareas);
                match estado {
                    Salida::EnCola if b.intentos > 0 => Ok(()),
                    Salida::EnCola => Err(fmt("No se pudo enviar ahora y se volverá a intentar solo: {}", &[t])),
                    Salida::Incierto => self.comprobar(c, id),
                    _ => Err(fmt("No se pudo enviar: {}", &[t])),
                }
            }
        }
    }
    fn despachar_uno(&self, c: &Cuenta, b: &Borrador, correo: &[u8]) -> Result<(), Fallo> {
        let para = mime::destinatarios(b).map_err(Fallo::Definitivo)?;
        if c.con.protocolo == Protocolo::Jmap {
            let j = self.jmap(c).map_err(Fallo::Pasajero)?;
            let d = self.al().carpeta_tipo(c.id, Tipo::Enviados).ok_or_else(|| Fallo::Definitivo(fmt("Esta cuenta no tiene una carpeta «{}».", &[&Tipo::Enviados.nombre()])))?;
            let id = j.agregar(&d.remoto, &["$seen"], correo).map_err(Fallo::Pasajero)?;
            let r = j.enviar(&id, &c.direccion, &para);
            // No salio: que no quede en Enviados como si hubiera salido.
            if matches!(r, Err(Fallo::Pasajero(_) | Fallo::Definitivo(_))) {
                let _ = j.borrar(&[id]);
            }
            return r;
        }
        let s = self.credencial(c).map_err(|t| if super::es_de_acceso(&t) { Fallo::Definitivo(t) } else { Fallo::Pasajero(t) })?;
        smtp::enviar(&c.con.smtp, &entrada(c, &s), &c.direccion, &para, correo)
    }
    /// Ya salio: lo que queda es ordenar. Nada de esto puede volver a enviarlo.
    fn enviado(&self, c: &Cuenta, b: &Borrador, correo: Option<&[u8]>) {
        {
            let al = self.al();
            let _ = al.borrar_borrador(b.id);
            if b.seguir > 0 {
                let _ = al.seguir(b);
            }
            if !b.responde_a.is_empty() {
                al.marcar_respondido(&b.responde_a);
            }
            for (n, d) in [&b.para, &b.cc, &b.cco].iter().flat_map(|t| mime::direcciones(t)) {
                al.ver_contacto(&n, &d, ahora(), true);
            }
        }
        self.aviso(fmt("Enviado: {}", &[&if b.asunto.is_empty() { tr("(sin asunto)") } else { &b.asunto }]), false);
        if !b.remoto.is_empty() {
            self.pedir(c.id, Orden::OlvidarBorrador(b.remoto.clone()));
        }
        // Gmail y Microsoft lo guardan solos en Enviados. En los demas lo deja Mail.
        let solo = c.con.protocolo == Protocolo::Jmap || ["gmail.com", "googlemail.com", "office365.com", "outlook.com"].iter().any(|h| c.con.smtp.host.ends_with(h));
        let enviados = self.al().carpeta_tipo(c.id, Tipo::Enviados).filter(|_| !solo);
        if let (Some(d), Some(m)) = (enviados, correo) {
            if let Err(e) = self.con_imap(c, |i| i.agregar(&d.remoto, "\\Seen", m)) {
                self.aviso(fmt("El correo se envió, pero no quedó copia en Enviados: {}", &[&e]), true);
            }
        }
        self.pedir(c.id, Orden::Cola);
        self.pedir(c.id, Orden::Sincronizar { completa: true });
        self.pedir(0, Orden::Tareas);
    }
    /// ¿Salio el correo en duda? Solo se puede saber donde el proveedor guarda los enviados por su cuenta.
    pub(super) fn comprobar(&self, c: &Cuenta, id: i64) -> Res<()> {
        let Some(b) = self.al().borrador(id).filter(|b| b.estado == Salida::Incierto) else { return Ok(()) };
        let solo = ["gmail.com", "googlemail.com", "office365.com", "outlook.com"].iter().any(|h| c.con.smtp.host.ends_with(h));
        let enviados = self.al().carpeta_tipo(c.id, Tipo::Enviados).filter(|_| solo && c.con.protocolo == Protocolo::Imap);
        if let Some(d) = enviados {
            let v = self.con_imap(c, |i| i.abrir(&d.remoto, false).and_then(|_| i.buscar_texto(&[("HEADER Message-ID", &b.msgid)], "")))?;
            if !v.is_empty() {
                self.enviado(c, &b, None);
                return Ok(());
            }
        }
        Err(fmt("No se sabe si «{}» llegó a salir. Revísalo en Programados antes de enviarlo de nuevo.", &[&b.asunto]))
    }
    /// La persona reviso un envio en duda y dice que si salio.
    pub fn dar_por_enviado(&self, b: &Borrador) {
        let c = self.al().cuenta(b.cuenta);
        if let Some(c) = c {
            self.enviado(&c, b, None);
        }
    }

    // -------------------------------------------------------------------------------- borradores

    /// Deja en el servidor la ultima version. Primero sube la nueva y despues quita la anterior: si se
    /// corta, puede quedar una de mas, pero nunca ninguna.
    pub(super) fn subir_borrador(&self, c: &Cuenta, id: i64) -> Res<()> {
        if !c.pref.subir_borradores {
            return Ok(());
        }
        let Some(b) = self.al().borrador(id).filter(|b| b.estado == Salida::Borrador && b.fecha > b.subido && !b.vacio()) else { return Ok(()) };
        let Some(d) = self.al().carpeta_tipo(c.id, Tipo::Borradores) else { return Ok(()) };
        // A medio escribir puede haber direcciones incompletas: esas se quedan aqui.
        let solo_validas = |t: &str| mime::direcciones(t).into_iter().filter(|d| direccion_valida(&d.1)).map(|(n, d)| if n.is_empty() { d } else { format!("{n} <{d}>") }).collect::<Vec<_>>().join(", ");
        let limpio = Borrador { para: solo_validas(&b.para), cc: solo_validas(&b.cc), cco: solo_validas(&b.cco), ..b.clone() };
        let m = self.armar(c, &limpio, ahora(), true)?;
        let t = ahora();
        let nuevo = if c.con.protocolo == Protocolo::Jmap {
            Some(self.jmap(c)?.agregar(&d.remoto, &["$draft", "$seen"], &m)?)
        } else {
            let msgid = b.msgid.clone();
            self.con_imap(c, |i| match i.agregar(&d.remoto, "\\Draft \\Seen", &m)? {
                Some(u) => Ok(Some(u.to_string())),
                // Sin UIDPLUS hay que buscar cual quedo: la ultima con su Message-ID.
                None => Ok(i.abrir(&d.remoto, false).and_then(|_| i.buscar_texto(&[("HEADER Message-ID", &msgid)], ""))?.last().map(i64::to_string)),
            })?
        };
        let viejo = b.remoto.clone();
        self.al().borrador_subido(id, nuevo.as_deref().unwrap_or(""), t);
        if !viejo.is_empty() && nuevo.as_deref() != Some(&viejo) {
            self.olvidar_borrador(c, &viejo)?;
        }
        // Pudo descartarse mientras subia.
        let sigue = self.al().borrador(id).is_some();
        if !sigue {
            if let Some(n) = nuevo {
                self.olvidar_borrador(c, &n)?;
            }
        }
        Ok(())
    }
    pub(super) fn olvidar_borrador(&self, c: &Cuenta, remoto: &str) -> Res<()> {
        let Some(d) = self.al().carpeta_tipo(c.id, Tipo::Borradores) else { return Ok(()) };
        if c.con.protocolo == Protocolo::Jmap {
            self.jmap(c)?.borrar(&[remoto.to_string()])?;
        } else if let Ok(uid) = remoto.parse::<i64>() {
            self.con_imap(c, |i| i.asegurar(&d.remoto, true).and_then(|_| i.borrar(&[uid])))?;
        }
        self.al().quitar_remoto(c.id, remoto)
    }
}

fn tipo_imagen(b: &[u8]) -> &'static str {
    match b {
        [0x89, b'P', ..] => "image/png",
        [b'G', b'I', b'F', ..] => "image/gif",
        _ => "image/jpeg",
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn adjuntos_de_otro_mensaje() {
        let a = Adjunto { id: 7, nombre: "a|b.pdf".into(), tam: 12, ..Default::default() };
        assert_eq!(de_mensaje(&a_mensaje(&a)), Some((7, "a|b.pdf", 12)));
        assert_eq!(de_mensaje("C:\\adj:7|1|x"), None);
    }
}

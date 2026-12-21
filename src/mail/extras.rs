//! Lo demas que guarda la base: cambios que esperan llegar al servidor, la salida, etiquetas, contactos,
//! plantillas, firmas, reglas, pospuestos y seguimientos.

use std::path::PathBuf;

use rusqlite::{params, OptionalExtension};

use super::almacen::{e, Almacen};
use super::filtros::Regla;
use super::modelo::*;
use super::red::Res;
use crate::i18n::tr;

/// Un cambio hecho en este equipo que el servidor todavia no conoce.
#[derive(Clone, Debug, PartialEq)]
pub struct Operacion {
    pub id: i64,
    pub clase: String,
    pub mensaje: i64,
    /// Donde estaba al pedirlo.
    pub carpeta: i64,
    pub remoto: String,
    /// Carpeta de destino o nombre de la etiqueta.
    pub dato: String,
    pub si: bool,
    pub intentos: u32,
}

const EN_CAMINO: &str = "mov-";

impl Almacen {
    // --------------------------------------------------------------------------- cambios en cola

    fn lugar(&self, m: i64) -> Res<(i64, i64, String)> {
        self.c.query_row("SELECT cuenta, carpeta, remoto FROM mensajes WHERE id=?", [m], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(|_| tr("Ese mensaje ya no está en este equipo.").to_string())
    }
    #[allow(clippy::too_many_arguments)]
    fn encolar(&self, cuenta: i64, clase: &str, m: i64, carpeta: i64, remoto: &str, dato: &str, si: bool) -> Res<i64> {
        self.c.execute("INSERT INTO operaciones(cuenta, clase, mensaje, carpeta, remoto, dato, si) VALUES(?,?,?,?,?,?,?)", params![cuenta, clase, m, carpeta, remoto, dato, si]).map_err(e)?;
        Ok(self.c.last_insert_rowid())
    }
    /// Deja pedido un cambio de marca o de etiqueta. Uno contrario que no haya salido se anula.
    pub fn pedir_marca(&self, m: i64, clase: &str, dato: &str, si: bool) -> Res<()> {
        let (cuenta, carpeta, remoto) = self.lugar(m)?;
        if remoto.starts_with("local-") {
            return Ok(());
        }
        self.c.execute("DELETE FROM operaciones WHERE mensaje=? AND clase=? AND dato=? AND en_curso=0", params![m, clase, dato]).map_err(e)?;
        self.encolar(cuenta, clase, m, carpeta, &remoto, dato, si).map(|_| ())
    }
    /// Mueve aqui al tiro y lo deja pedido al servidor. Volver a moverlo antes de que salga corrige el
    /// pedido, y devolverlo a su lugar lo anula.
    pub fn pedir_mover(&self, m: i64, destino: i64) -> Res<()> {
        let (cuenta, carpeta, remoto) = self.lugar(m)?;
        if carpeta == destino {
            return Ok(());
        }
        if remoto.starts_with("local-") {
            return Err(tr("Este mensaje ya no está en el servidor: solo queda la copia de este equipo.").into());
        }
        let poner = |r: &str, c: i64| self.c.execute("UPDATE mensajes SET carpeta=?, remoto=?, pospuesto=0 WHERE id=?", params![c, r, m]).map_err(e).map(|_| ());
        if remoto.starts_with(EN_CAMINO) {
            let o: Option<(i64, i64, String, bool)> = self.c.query_row("SELECT id, carpeta, remoto, en_curso FROM operaciones WHERE mensaje=? AND clase='mover' ORDER BY id DESC LIMIT 1", [m], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional().map_err(e)?;
            return match o {
                Some((id, origen, r, false)) if origen == destino => {
                    self.c.execute("DELETE FROM operaciones WHERE id=?", [id]).map_err(e)?;
                    poner(&r, destino)
                }
                Some((id, _, _, false)) => {
                    self.c.execute("UPDATE operaciones SET dato=? WHERE id=?", params![destino.to_string(), id]).map_err(e)?;
                    poner(&remoto, destino)
                }
                _ => Err(tr("Ese mensaje se está moviendo. Espera un momento.").into()),
            };
        }
        let id = self.encolar(cuenta, "mover", m, carpeta, &remoto, &destino.to_string(), true)?;
        poner(&format!("{EN_CAMINO}{id}"), destino)
    }
    /// Eliminar para siempre, tambien en el servidor. Si esta fijado, queda la copia de este equipo.
    pub fn pedir_borrar(&self, m: i64) -> Res<()> {
        let (cuenta, carpeta, remoto) = self.lugar(m)?;
        if remoto.starts_with(EN_CAMINO) {
            return Err(tr("Ese mensaje se está moviendo. Espera un momento.").into());
        }
        if remoto.starts_with("local-") {
            return self.quitar_mensaje(m);
        }
        self.encolar(cuenta, "borrar", m, carpeta, &remoto, "", true)?;
        self.ya_no_esta(m)
    }

    /// Toma el proximo grupo de cambios iguales de una cuenta (misma carpeta, misma accion).
    pub fn tomar_operaciones(&self, cuenta: i64) -> Res<Vec<Operacion>> {
        let mut s = self.c.prepare_cached("SELECT id, clase, mensaje, carpeta, remoto, dato, si, intentos FROM operaciones WHERE cuenta=? AND en_curso=0 ORDER BY id LIMIT 200").map_err(e)?;
        let v: Vec<Operacion> = s.query_map([cuenta], |r| Ok(Operacion { id: r.get(0)?, clase: r.get(1)?, mensaje: r.get(2)?, carpeta: r.get(3)?, remoto: r.get(4)?, dato: r.get(5)?, si: r.get(6)?, intentos: r.get(7)? })).and_then(|x| x.collect()).map_err(e)?;
        let mut grupo: Vec<Operacion> = Vec::new();
        for mut o in v {
            // Las marcas valen donde este ahora el mensaje: pudo moverse entre medio.
            if !matches!(o.clase.as_str(), "mover" | "borrar") {
                // Pero si el movimiento se pidio despues, todavia esta donde estaba.
                let antes_de_mover = |r: &str| r.strip_prefix(EN_CAMINO).and_then(|n| n.parse::<i64>().ok()).is_some_and(|n| o.id < n);
                if let Some((_, c, r)) = self.lugar(o.mensaje).ok().filter(|x| !antes_de_mover(&x.2)) {
                    (o.carpeta, o.remoto) = (c, r);
                }
            }
            match grupo.first() {
                None => grupo.push(o),
                Some(p) if (&p.clase, p.carpeta, &p.dato, p.si) == (&o.clase, o.carpeta, &o.dato, o.si) => grupo.push(o),
                _ => break,
            }
        }
        for o in &grupo {
            self.c.execute("UPDATE operaciones SET en_curso=1 WHERE id=?", [o.id]).map_err(e)?;
        }
        Ok(grupo)
    }
    pub fn operacion_hecha(&self, o: &Operacion, nuevo: Option<&str>) -> Res<()> {
        self.c.execute("DELETE FROM operaciones WHERE id=?", [o.id]).map_err(e)?;
        if o.clase != "mover" {
            return Ok(());
        }
        let destino: i64 = o.dato.parse().unwrap_or(0);
        match nuevo {
            Some(r) => {
                // Si el servidor ya lo habia mostrado ahi (Gmail), se quita el repetido.
                let otro: Option<i64> = self.c.query_row("SELECT id FROM mensajes WHERE carpeta=? AND remoto=? AND id<>?", params![destino, r, o.mensaje], |r| r.get(0)).optional().map_err(e)?;
                if let Some(x) = otro {
                    self.quitar_mensaje(x)?;
                }
                self.c.execute("UPDATE mensajes SET remoto=? WHERE id=? AND carpeta=?", params![r, o.mensaje, destino]).map_err(e).map(|_| ())
            }
            // Sin su numero nuevo no se puede seguir: la proxima sincronizacion lo trae de vuelta.
            None => self.ya_no_esta(o.mensaje),
        }
    }
    /// No hubo red: queda para la proxima. Si el servidor lo rechazo varias veces, se deshace aqui.
    /// Devuelve si se deshizo.
    pub fn operacion_fallida(&self, o: &Operacion, rechazada: bool) -> Res<bool> {
        if !rechazada || o.intentos < 2 {
            self.c.execute("UPDATE operaciones SET en_curso=0, intentos=intentos+? WHERE id=?", params![rechazada, o.id]).map_err(e)?;
            return Ok(false);
        }
        self.c.execute("DELETE FROM operaciones WHERE id=?", [o.id]).map_err(e)?;
        if o.clase == "mover" {
            self.c.execute("UPDATE OR IGNORE mensajes SET carpeta=?, remoto=? WHERE id=?", params![o.carpeta, o.remoto, o.mensaje]).map_err(e)?;
        }
        Ok(true)
    }
    /// Al abrir: lo que quedo tomado por un proceso que se corto vuelve a la cola.
    pub fn soltar_operaciones(&self) {
        let _ = self.c.execute("UPDATE operaciones SET en_curso=0", []);
    }
    pub fn operaciones(&self, cuenta: i64) -> u32 {
        self.c.query_row("SELECT COUNT(*) FROM operaciones WHERE cuenta=?", [cuenta], |r| r.get(0)).unwrap_or(0)
    }
    pub fn marcar_respondido(&self, msgid: &str) {
        for m in self.ids("SELECT id FROM mensajes WHERE msgid=? AND respondido=0", msgid) {
            let _ = self.c.execute("UPDATE mensajes SET respondido=1 WHERE id=?", [m]);
            let _ = self.pedir_marca(m, "respondido", "", true);
        }
    }
    fn ids(&self, sql: &str, p: &str) -> Vec<i64> {
        self.c.prepare_cached(sql).and_then(|mut s| s.query_map([p], |r| r.get(0))?.collect()).unwrap_or_default()
    }

    // ------------------------------------------------------------------------------------ salida

    /// El correo ya armado que espera su hora.
    pub fn sobre(&self, id: i64) -> PathBuf {
        self.dir.join("salida").join(format!("{id}.eml"))
    }
    /// Pone el correo en la salida. Desde aqui no cambia: lo que se envia es lo que quedo armado.
    pub fn programar(&self, id: i64, correo: &[u8], cuando: i64) -> Res<()> {
        let t = self.sobre(id).with_extension("parte");
        std::fs::write(&t, correo).and_then(|_| std::fs::rename(&t, self.sobre(id))).map_err(|x| x.to_string())?;
        self.c.execute("UPDATE borradores SET estado=1, enviar_en=?, intentos=0, tomado=0, error='' WHERE id=? AND enviar_en>0 AND estado IN (0,3)", params![cuando, id]).map_err(e).map(|_| ())
    }
    pub fn pedir_envio(&self, id: i64, cuando: i64) {
        let _ = self.c.execute("UPDATE borradores SET enviar_en=?, fecha=?, intentos=0, error='' WHERE id=? AND estado IN (0,3)", params![cuando.max(1), ahora(), id]);
    }
    /// Los que la persona mando a enviar y todavia no estan armados: (id, cuenta, para cuando).
    pub fn envios_pedidos(&self) -> Vec<(i64, i64, i64)> {
        self.c.prepare_cached("SELECT id, cuenta, enviar_en FROM borradores WHERE estado=0 AND enviar_en>0 AND cuenta<>0").and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?.collect()).unwrap_or_default()
    }
    /// ¿Sigue en pie el envio? La persona pudo deshacerlo mientras se armaba.
    pub fn sigue_pedido(&self, id: i64) -> bool {
        self.c.query_row("SELECT 1 FROM borradores WHERE id=? AND enviar_en>0 AND estado IN (0,3)", [id], |_| Ok(())).is_ok()
    }
    /// Vuelve a borradores. False si ya se esta enviando: ahi no hay vuelta atras.
    pub fn cancelar_envio(&self, id: i64) -> bool {
        let ok = self.c.execute("UPDATE borradores SET estado=0, enviar_en=0 WHERE id=? AND (estado IN (1,3) OR (estado=0 AND enviar_en>0))", [id]).unwrap_or(0) == 1;
        if ok {
            let _ = std::fs::remove_file(self.sobre(id));
        }
        ok
    }
    /// Reserva un correo para enviarlo. Es una sola orden de SQLite: aunque la ventana y la tarea de
    /// Windows lleguen juntas, gana una.
    pub fn tomar_envio(&self, id: i64) -> bool {
        self.c.execute("UPDATE borradores SET estado=2, tomado=?1 WHERE id=?2 AND estado=1 AND enviar_en<=?1", params![ahora(), id]).unwrap_or(0) == 1
    }
    pub fn envio_fallido(&self, id: i64, estado: Salida, error: &str) {
        let _ = match estado {
            // Cada vez espera mas: 1, 2, 4… minutos, hasta una hora.
            Salida::EnCola => self.c.execute("UPDATE borradores SET estado=1, error=?1, enviar_en=?2+60*MIN(60, 1<<MIN(intentos,6)), intentos=intentos+1 WHERE id=?3", params![error, ahora(), id]),
            s => self.c.execute("UPDATE borradores SET estado=?1, error=?2, enviar_en=CASE WHEN ?1=0 THEN 0 ELSE enviar_en END WHERE id=?3", params![s as i64, error, id]),
        };
    }
    pub fn adelantar(&self, id: i64) {
        let _ = self.c.execute("UPDATE borradores SET enviar_en=? WHERE id=? AND estado=1", params![ahora(), id]);
    }
    /// Los que ya pueden salir.
    pub fn por_enviar(&self) -> Vec<(i64, i64)> {
        self.c.prepare_cached("SELECT id, cuenta FROM borradores WHERE estado=1 AND enviar_en<=? AND cuenta<>0 ORDER BY enviar_en").and_then(|mut s| s.query_map([ahora()], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).unwrap_or_default()
    }
    pub fn proximo_envio(&self) -> Option<i64> {
        self.c.query_row("SELECT MIN(enviar_en) FROM borradores WHERE enviar_en>0 AND estado IN (0,1) AND cuenta<>0", [], |r| r.get(0)).ok().flatten()
    }
    /// Cuando vuelve el proximo pospuesto o toca el proximo recordatorio.
    pub fn proximo_despertar(&self) -> Option<i64> {
        self.c.query_row("SELECT MIN(t) FROM (SELECT MIN(pospuesto) t FROM mensajes WHERE pospuesto>0 UNION ALL SELECT MIN(recordar) FROM mensajes WHERE recordar>0 UNION ALL SELECT MIN(vence) FROM seguimientos)", [], |r| r.get(0)).ok().flatten()
    }
    pub fn msgid_de(&self, carpeta: i64, uid: i64) -> Option<String> {
        self.c.query_row("SELECT msgid FROM mensajes WHERE carpeta=? AND remoto=? AND msgid<>''", params![carpeta, uid.to_string()], |r| r.get(0)).ok()
    }
    pub fn ids_de(&self, carpeta: i64) -> Vec<i64> {
        self.ids("SELECT id FROM mensajes WHERE carpeta=CAST(? AS INTEGER)", &carpeta.to_string())
    }
    /// Los mensajes de una conversacion. `carpeta`: solo los que estan ahi.
    pub fn del_hilo(&self, hilo: i64, carpeta: Option<i64>) -> Vec<i64> {
        self.c.prepare_cached("SELECT id FROM mensajes WHERE hilo=?1 AND (?2 IS NULL OR carpeta=?2)").and_then(|mut s| s.query_map(params![hilo, carpeta], |r| r.get(0))?.collect()).unwrap_or_default()
    }
    pub fn quitar_remoto(&self, cuenta: i64, remoto: &str) -> Res<()> {
        let v: Vec<i64> = self.c.prepare_cached("SELECT id FROM mensajes WHERE cuenta=? AND remoto=?").and_then(|mut s| s.query_map(params![cuenta, remoto], |r| r.get(0))?.collect()).map_err(e)?;
        v.into_iter().try_for_each(|m| self.ya_no_esta(m))
    }
    pub fn renombrada(&self, carpeta: i64, remoto: &str) -> Res<()> {
        self.c.execute("UPDATE OR IGNORE carpetas SET remoto=? WHERE id=?", params![remoto, carpeta]).map_err(e).map(|_| ())
    }
    /// JMAP: un mensaje nuevo, o uno conocido que cambio de marcas o de carpeta. Devuelve el id si es nuevo.
    pub fn recibir(&mut self, cuenta: i64, carpeta: i64, n: &Nuevo) -> Res<Option<i64>> {
        let ya: Option<i64> = self.c.query_row("SELECT id FROM mensajes WHERE cuenta=? AND remoto=?", params![cuenta, n.remoto], |r| r.get(0)).optional().map_err(e)?;
        let Some(id) = ya else { return Ok(self.insertar(cuenta, carpeta, std::slice::from_ref(n), false)?.pop()) };
        // Lo que se cambio aqui y sigue en cola manda sobre lo que dice el servidor.
        if self.c.query_row("SELECT 1 FROM operaciones WHERE mensaje=?", [id], |_| Ok(())).is_err() {
            self.c.execute("UPDATE mensajes SET carpeta=?, leido=?, importante=?, respondido=? WHERE id=?", params![carpeta, n.leido, n.importante, n.respondido, id]).map_err(e)?;
            super::almacen::poner_etiquetas(&self.c, cuenta, id, &n.etiquetas)?;
        }
        Ok(None)
    }

    /// Un envio que lleva demasiado rato tomado es de un proceso que se corto: no se sabe si salio.
    /// Devuelve todos los que estan en duda.
    pub fn envios_en_duda(&self) -> Vec<(i64, i64)> {
        let _ = self.c.execute("UPDATE borradores SET estado=3, error=? WHERE estado=2 AND tomado<?", params![tr("El envío se interrumpió y no se sabe si el correo salió."), ahora() - 900]);
        self.c.prepare_cached("SELECT id, cuenta FROM borradores WHERE estado=3").and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).unwrap_or_default()
    }
    pub fn borrador_subido(&self, id: i64, remoto: &str, cuando: i64) {
        let _ = self.c.execute("UPDATE borradores SET remoto=?, subido=? WHERE id=?", params![remoto, cuando, id]);
    }

    // --------------------------------------------------------------------------------- etiquetas

    pub fn etiquetas(&self) -> Vec<Etiqueta> {
        self.c.prepare_cached("SELECT id, cuenta, nombre, color, remoto FROM etiquetas ORDER BY nombre COLLATE NOCASE").and_then(|mut s| s.query_map([], |r| Ok(Etiqueta { id: r.get(0)?, cuenta: r.get(1)?, nombre: r.get(2)?, color: r.get(3)?, remoto: r.get(4)? }))?.collect()).unwrap_or_default()
    }
    pub fn crear_etiqueta(&self, cuenta: i64, nombre: &str, color: u8, remoto: &str) -> Res<i64> {
        self.c.execute("INSERT INTO etiquetas(cuenta, nombre, color, remoto) VALUES(?,?,?,?) ON CONFLICT(cuenta, nombre) DO UPDATE SET remoto=CASE WHEN excluded.remoto<>'' THEN excluded.remoto ELSE remoto END", params![cuenta, nombre.trim(), color, remoto]).map_err(e)?;
        self.c.query_row("SELECT id FROM etiquetas WHERE cuenta=? AND nombre=?", params![cuenta, nombre.trim()], |r| r.get(0)).map_err(e)
    }
    pub fn pintar_etiqueta(&self, nombre: &str, color: u8) {
        let _ = self.c.execute("UPDATE etiquetas SET color=? WHERE nombre=?", params![color, nombre]);
    }
    /// Deja de usarla en este equipo. En el servidor los mensajes la conservan.
    pub fn olvidar_etiqueta(&self, nombre: &str) {
        let _ = self.c.execute("DELETE FROM etiquetas WHERE nombre=?", [nombre]);
    }
    /// Pone o quita una etiqueta. `remota`: como se llama en el servidor, si esa cuenta las guarda.
    pub fn etiquetar(&self, m: i64, nombre: &str, si: bool, remota: Option<&str>) -> Res<()> {
        let (cuenta, _, _) = self.lugar(m)?;
        let color = self.etiquetas().iter().find(|x| x.nombre == nombre).map_or(nombre.len() as u8 % 8, |x| x.color);
        let id = self.crear_etiqueta(cuenta, nombre, color, remota.unwrap_or(""))?;
        let n = if si { self.c.execute("INSERT OR IGNORE INTO mensaje_etiqueta VALUES(?,?)", params![m, id]) } else { self.c.execute("DELETE FROM mensaje_etiqueta WHERE mensaje=? AND etiqueta=?", params![m, id]) }.map_err(e)?;
        match remota {
            Some(r) if n > 0 => self.pedir_marca(m, "etiqueta", r, si),
            _ => Ok(()),
        }
    }

    // -------------------------------------------------------------- pospuestos, pendientes, seguir

    pub fn posponer(&self, m: i64, hasta: i64) -> Res<()> {
        self.c.execute("UPDATE mensajes SET pospuesto=? WHERE id=?", params![hasta, m]).map_err(e).map(|_| ())
    }
    pub fn recordar(&self, m: i64, cuando: i64) -> Res<()> {
        self.c.execute("UPDATE mensajes SET recordar=?1, pendiente=CASE WHEN ?1>0 THEN 1 ELSE pendiente END WHERE id=?2", params![cuando, m]).map_err(e).map(|_| ())
    }
    /// Los pospuestos que ya cumplieron su plazo vuelven arriba de la lista. Devuelve cuales.
    pub fn despertar(&self) -> Vec<i64> {
        let v = self.ids("SELECT id FROM mensajes WHERE pospuesto>0 AND pospuesto<=CAST(? AS INTEGER)", &ahora().to_string());
        for m in &v {
            let _ = self.c.execute("UPDATE mensajes SET orden=?, pospuesto=0 WHERE id=?", params![ahora(), m]);
        }
        v
    }
    pub fn recordatorios(&self) -> Vec<i64> {
        let v = self.ids("SELECT id FROM mensajes WHERE recordar>0 AND recordar<=CAST(? AS INTEGER)", &ahora().to_string());
        let _ = self.c.execute("UPDATE mensajes SET recordar=0 WHERE recordar>0 AND recordar<=?", [ahora()]);
        v
    }
    pub fn seguir(&self, b: &Borrador) -> Res<()> {
        self.c.execute("INSERT INTO seguimientos(cuenta, msgid, asunto, para, vence) VALUES(?,?,?,?,?)", params![b.cuenta, b.msgid, b.asunto, b.para, ahora() + b.seguir as i64 * DIA]).map_err(e).map(|_| ())
    }
    /// Correos enviados que nadie contesto en su plazo: (asunto, para). Los contestados se olvidan.
    pub fn sin_respuesta(&self) -> Vec<(String, String)> {
        let _ = self.c.execute("DELETE FROM seguimientos WHERE EXISTS(SELECT 1 FROM mensajes m WHERE m.cuenta=seguimientos.cuenta AND m.mio=0 AND instr(' '||m.refs||' ', ' '||seguimientos.msgid||' ')>0)", []);
        let v = self.c.prepare_cached("SELECT asunto, para, msgid FROM seguimientos WHERE vence<=?").and_then(|mut s| s.query_map([ahora()], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?.collect::<rusqlite::Result<Vec<_>>>()).unwrap_or_default();
        let _ = self.c.execute("DELETE FROM seguimientos WHERE vence<=?", [ahora()]);
        v.into_iter()
            .map(|(a, p, id)| {
                let _ = self.c.execute("UPDATE mensajes SET pendiente=1 WHERE msgid=?", [id]);
                (a, p)
            })
            .collect()
    }

    // --------------------------------------------------------------------------------- contactos

    pub fn contactos(&self) -> Vec<Contacto> {
        self.c.prepare_cached("SELECT id, nombre, correo, empresa, telefono, notas, favorito, propio, veces, ultimo FROM contactos WHERE oculto=0 ORDER BY favorito DESC, CASE WHEN nombre<>'' THEN nombre ELSE correo END COLLATE NOCASE").and_then(|mut s| s.query_map([], |r| Ok(Contacto { id: r.get(0)?, nombre: r.get(1)?, correo: r.get(2)?, empresa: r.get(3)?, telefono: r.get(4)?, notas: r.get(5)?, favorito: r.get(6)?, propio: r.get(7)?, veces: r.get(8)?, ultimo: r.get(9)? }))?.collect()).unwrap_or_default()
    }
    pub fn guardar_contacto(&self, c: &Contacto) -> Res<i64> {
        if !super::smtp::direccion_valida(c.correo.trim()) {
            return Err(crate::i18n::fmt("«{}» no es una dirección de correo.", &[&c.correo]));
        }
        if c.id != 0 {
            self.c.execute("UPDATE contactos SET nombre=?1, correo=?2, empresa=?3, telefono=?4, notas=?5, favorito=?6, propio=1 WHERE id=?7", params![c.nombre.trim(), c.correo.trim(), c.empresa.trim(), c.telefono.trim(), c.notas, c.favorito, c.id]).map_err(|_| tr("Ya hay un contacto con ese correo.").to_string())?;
            return Ok(c.id);
        }
        self.c.execute("INSERT INTO contactos(nombre, correo, empresa, telefono, notas, favorito, propio) VALUES(?1,?2,?3,?4,?5,?6,1) ON CONFLICT(correo) DO UPDATE SET nombre=CASE WHEN excluded.nombre<>'' THEN excluded.nombre ELSE nombre END, empresa=CASE WHEN excluded.empresa<>'' THEN excluded.empresa ELSE empresa END,
            telefono=CASE WHEN excluded.telefono<>'' THEN excluded.telefono ELSE telefono END, notas=CASE WHEN excluded.notas<>'' THEN excluded.notas ELSE notas END, propio=1, oculto=0", params![c.nombre.trim(), c.correo.trim(), c.empresa.trim(), c.telefono.trim(), c.notas, c.favorito]).map_err(e)?;
        self.c.query_row("SELECT id FROM contactos WHERE correo=?", [c.correo.trim()], |r| r.get(0)).map_err(e)
    }
    /// Queda oculto y no borrado: si no, volveria solo con el proximo correo.
    pub fn quitar_contacto(&self, id: i64) {
        let _ = self.c.execute("UPDATE contactos SET oculto=1, propio=0, favorito=0, notas='', telefono='', empresa='' WHERE id=?", [id]);
    }
    /// Anota a quien aparecio en un correo, sin pisar lo que edito la persona.
    pub fn ver_contacto(&self, nombre: &str, correo: &str, fecha: i64, le_escribi: bool) {
        if !super::smtp::direccion_valida(correo) || automatico(correo) {
            return;
        }
        let _ = self.c.execute(
            "INSERT INTO contactos(nombre, correo, veces, ultimo) VALUES(?1,?2,?3,?4) ON CONFLICT(correo) DO UPDATE SET veces=veces+?3, ultimo=MAX(ultimo,?4), nombre=CASE WHEN propio=0 AND ?1<>'' THEN ?1 ELSE nombre END",
            params![nombre.trim_matches(['"', '\'']).trim(), correo, le_escribi, fecha],
        );
    }
    /// Para autocompletar: primero a quienes mas se les escribe.
    pub fn sugerir(&self, t: &str) -> Vec<Contacto> {
        let t = t.trim().to_lowercase();
        if t.is_empty() {
            return Vec::new();
        }
        let mut v: Vec<(bool, Contacto)> = self
            .contactos()
            .into_iter()
            .filter_map(|c| {
                let (n, m) = (c.nombre.to_lowercase(), c.correo.to_lowercase());
                let empieza = m.starts_with(&t) || n.split_whitespace().any(|p| p.starts_with(&t)) || n.starts_with(&t);
                (empieza || m.contains(&t)).then_some((!empieza, c))
            })
            .collect();
        v.sort_by_key(|(no, c)| (*no, !c.favorito, std::cmp::Reverse(c.veces), std::cmp::Reverse(c.ultimo)));
        v.into_iter().take(6).map(|x| x.1).collect()
    }
    pub fn es_favorito(&self, correo: &str) -> bool {
        self.c.query_row("SELECT 1 FROM contactos WHERE correo=? AND favorito=1", [correo], |_| Ok(())).is_ok()
    }
    /// Los ultimos correos con alguien, en los dos sentidos: (mensaje, asunto, fecha, lo escribi yo).
    pub fn historial(&self, correo: &str) -> Vec<(i64, String, i64, bool)> {
        self.c.prepare_cached("SELECT MAX(id), asunto, fecha, mio FROM mensajes WHERE de_dir=?1 COLLATE NOCASE OR instr(lower(para||' '||cc), lower(?1))>0 GROUP BY clave ORDER BY fecha DESC LIMIT 30").and_then(|mut s| s.query_map([correo], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect()).unwrap_or_default()
    }
    /// Junta contactos repetidos en el primero. Los demas quedan ocultos.
    pub fn unir_contactos(&self, v: &[Contacto]) -> Res<()> {
        let Some((p, resto)) = v.split_first() else { return Ok(()) };
        let mut c = p.clone();
        for x in resto {
            for (a, b) in [(&mut c.nombre, &x.nombre), (&mut c.empresa, &x.empresa), (&mut c.telefono, &x.telefono)] {
                if a.is_empty() {
                    a.clone_from(b);
                }
            }
            c.notas = [c.notas.as_str(), x.notas.as_str(), x.correo.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n");
            c.favorito |= x.favorito;
        }
        self.guardar_contacto(&c)?;
        resto.iter().for_each(|x| self.quitar_contacto(x.id));
        Ok(())
    }

    // ------------------------------------------------------------- plantillas, firmas y reglas

    pub fn plantillas(&self) -> Vec<Plantilla> {
        self.c.prepare_cached("SELECT id, nombre, asunto, cuerpo, rapida FROM plantillas ORDER BY nombre COLLATE NOCASE").and_then(|mut s| s.query_map([], |r| Ok(Plantilla { id: r.get(0)?, nombre: r.get(1)?, asunto: r.get(2)?, cuerpo: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(), rapida: r.get(4)? }))?.collect()).unwrap_or_default()
    }
    pub fn guardar_plantilla(&self, p: &Plantilla) -> Res<()> {
        let c = serde_json::to_string(&p.cuerpo).map_err(|x| x.to_string())?;
        self.c.execute("INSERT OR REPLACE INTO plantillas VALUES(?,?,?,?,?)", params![(p.id != 0).then_some(p.id), p.nombre.trim(), p.asunto, c, p.rapida]).map_err(e).map(|_| ())
    }
    pub fn firmas(&self) -> Vec<Firma> {
        self.c.prepare_cached("SELECT id, nombre, cuenta, cuerpo, imagen, enlace FROM firmas ORDER BY nombre COLLATE NOCASE").and_then(|mut s| s.query_map([], |r| Ok(Firma { id: r.get(0)?, nombre: r.get(1)?, cuenta: r.get(2)?, cuerpo: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or_default(), imagen: r.get(4)?, enlace: r.get(5)? }))?.collect()).unwrap_or_default()
    }
    pub fn guardar_firma(&self, f: &Firma) -> Res<i64> {
        let c = serde_json::to_string(&f.cuerpo).map_err(|x| x.to_string())?;
        self.c.execute("INSERT OR REPLACE INTO firmas VALUES(?,?,?,?,?,?)", params![(f.id != 0).then_some(f.id), f.nombre.trim(), f.cuenta, c, f.imagen, f.enlace]).map_err(e)?;
        Ok(if f.id != 0 { f.id } else { self.c.last_insert_rowid() })
    }
    pub fn filtros(&self) -> Vec<Regla> {
        let v: Vec<(i64, String)> = self.c.prepare_cached("SELECT id, datos FROM filtros ORDER BY id").and_then(|mut s| s.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()).unwrap_or_default();
        v.into_iter().filter_map(|(id, t)| serde_json::from_str::<Regla>(&t).ok().map(|r| Regla { id, ..r })).collect()
    }
    pub fn guardar_filtro(&self, r: &Regla) -> Res<()> {
        let d = serde_json::to_string(r).map_err(|x| x.to_string())?;
        self.c.execute("INSERT OR REPLACE INTO filtros VALUES(?,?)", params![(r.id != 0).then_some(r.id), d]).map_err(e).map(|_| ())
    }
    /// De la tabla `plantillas`, `firmas` o `filtros`.
    pub fn quitar(&self, tabla: &'static str, id: i64) {
        debug_assert!(["plantillas", "firmas", "filtros"].contains(&tabla));
        let _ = self.c.execute(&format!("DELETE FROM {tabla} WHERE id=?"), [id]);
    }

    // ----------------------------------------------------------------------------------- ajustes

    pub fn ajustes(&self) -> Ajustes {
        self.c.query_row("SELECT valor FROM ajustes WHERE clave='mail'", [], |r| r.get::<_, String>(0)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    pub fn guardar_ajustes(&self, a: &Ajustes) -> Res<()> {
        self.c.execute("INSERT OR REPLACE INTO ajustes VALUES('mail', ?)", [serde_json::to_string(a).map_err(|x| x.to_string())?]).map_err(e).map(|_| ())
    }
    /// ¿Se muestran siempre las imagenes de internet de este remitente?
    pub fn confiable(&self, correo: &str) -> bool {
        self.c.query_row("SELECT 1 FROM confiables WHERE correo=?", [correo], |_| Ok(())).is_ok()
    }
    pub fn confiar(&self, correo: &str, si: bool) {
        let _ = if si { self.c.execute("INSERT OR IGNORE INTO confiables VALUES(?)", [correo]) } else { self.c.execute("DELETE FROM confiables WHERE correo=?", [correo]) };
    }
    pub fn confiables(&self) -> Vec<String> {
        self.c.prepare_cached("SELECT correo FROM confiables").and_then(|mut s| s.query_map([], |r| r.get(0))?.collect()).unwrap_or_default()
    }
}

/// Direcciones que nadie lee: no sirven como contacto.
fn automatico(correo: &str) -> bool {
    let l = correo.split('@').next().unwrap_or("").to_lowercase().replace(['-', '_', '.'], "");
    ["noreply", "donotreply", "noresponder", "nocontestar", "mailerdaemon", "postmaster", "bounce", "notification"].iter().any(|x| l.starts_with(x))
}

/// Grupos de contactos que parecen la misma persona: mismo nombre, o el mismo buzon escrito distinto
/// («ana.soto+x@gmail.com» y «anasoto@gmail.com»).
pub fn repetidos(v: &[Contacto]) -> Vec<Vec<Contacto>> {
    let buzon = |c: &str| {
        let (l, d) = c.rsplit_once('@').unwrap_or((c, ""));
        let d = d.to_lowercase().replace("googlemail.com", "gmail.com");
        let l = l.split('+').next().unwrap_or(l).to_lowercase();
        format!("{}@{d}", if d == "gmail.com" { l.replace('.', "") } else { l })
    };
    // Por clave y no de a pares: con miles de contactos comparar todos contra todos se nota.
    let mut donde: std::collections::HashMap<String, usize> = Default::default();
    let mut g: Vec<Vec<Contacto>> = Vec::new();
    for c in v {
        let n = c.nombre.trim().to_lowercase();
        let mut claves = vec![buzon(&c.correo)];
        // Un nombre de una sola palabra se repite demasiado entre personas distintas.
        if n.contains(' ') {
            claves.push(format!("n:{n}"));
        }
        let i = claves.iter().find_map(|k| donde.get(k)).copied().unwrap_or_else(|| {
            g.push(Vec::new());
            g.len() - 1
        });
        g[i].push(c.clone());
        claves.into_iter().for_each(|k| {
            donde.entry(k).or_insert(i);
        });
    }
    g.retain(|g| g.len() > 1);
    g.iter_mut().for_each(|g| g.sort_by_key(|c| (!c.propio, std::cmp::Reverse(c.veces))));
    g
}

/// Contactos de un archivo vCard (.vcf) o CSV (Google, Outlook).
pub fn leer_contactos(t: &str) -> Vec<Contacto> {
    let t = t.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    if t.to_uppercase().contains("BEGIN:VCARD") {
        // Las lineas largas siguen en la de abajo, que empieza con un espacio.
        let t = t.replace("\n ", "").replace("\n\t", "");
        let limpio = |v: &str| v.replace("\\,", ",").replace("\\;", ";").replace("\\n", " ").trim().to_string();
        let (mut v, mut c) = (Vec::new(), Contacto::default());
        for l in t.lines() {
            let Some((k, x)) = l.split_once(':') else { continue };
            let clave = k.split(';').next().unwrap_or("").rsplit('.').next().unwrap_or("").to_uppercase();
            let x = if k.to_uppercase().contains("QUOTED-PRINTABLE") { super::mime::texto_parte(&ParteTexto { codif: "quoted-printable".into(), ..Default::default() }, false, x.as_bytes()) } else { x.to_string() };
            match clave.as_str() {
                "BEGIN" => c = Contacto::default(),
                "FN" => c.nombre = limpio(&x),
                "EMAIL" if c.correo.is_empty() => c.correo = limpio(&x),
                "TEL" if c.telefono.is_empty() => c.telefono = limpio(&x),
                "ORG" => c.empresa = limpio(x.trim_end_matches(';')),
                "NOTE" => c.notas = limpio(&x),
                "END" if c.correo.contains('@') => v.push(std::mem::take(&mut c)),
                _ => {}
            }
        }
        return v;
    }
    let filas = csv(&t);
    let Some((cab, filas)) = filas.split_first() else { return Vec::new() };
    let cab: Vec<String> = cab.iter().map(|c| c.trim().to_lowercase()).collect();
    let col = |ks: &[&str]| ks.iter().find_map(|k| cab.iter().position(|c| c == k)).or_else(|| ks.iter().find_map(|k| cab.iter().position(|c| c.contains(k))));
    let (correo, nombre) = (col(&["e-mail 1 - value", "e-mail address", "email", "correo", "e-mail"]), col(&["display name", "nombre", "name"]));
    let (primero, apellido) = (col(&["first name", "given name"]), col(&["last name", "family name", "apellido"]));
    let (empresa, tel) = (col(&["organization name", "organization 1 - name", "company", "empresa"]), col(&["phone 1 - value", "mobile phone", "phone", "teléfono", "telefono"]));
    filas
        .iter()
        .filter_map(|f| {
            let g = |i: Option<usize>| i.and_then(|i| f.get(i)).map(|t| t.trim().to_string()).unwrap_or_default();
            let junto = format!("{} {}", g(primero), g(apellido)).trim().to_string();
            let c = Contacto { nombre: if junto.is_empty() { g(nombre) } else { junto }, correo: g(correo).split(" ::: ").next().unwrap_or("").to_string(), empresa: g(empresa), telefono: g(tel), ..Default::default() };
            c.correo.contains('@').then_some(c)
        })
        .collect()
}

fn csv(t: &str) -> Vec<Vec<String>> {
    let primera = t.lines().next().unwrap_or("");
    let sep = if primera.matches(';').count() > primera.matches(',').count() { ';' } else { ',' };
    let (mut filas, mut f, mut c, mut dentro) = (Vec::new(), Vec::new(), String::new(), false);
    let mut it = t.chars().peekable();
    while let Some(x) = it.next() {
        match x {
            '"' if dentro && it.peek() == Some(&'"') => {
                it.next();
                c.push('"');
            }
            '"' => dentro = !dentro,
            x if x == sep && !dentro => f.push(std::mem::take(&mut c)),
            '\n' if !dentro => {
                f.push(std::mem::take(&mut c));
                filas.push(std::mem::take(&mut f));
            }
            x => c.push(x),
        }
    }
    if !c.is_empty() || !f.is_empty() {
        f.push(c);
        filas.push(f);
    }
    filas
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn importar_y_repetidos() {
        let v = leer_contactos("BEGIN:VCARD\r\nFN:Ana Soto\r\nitem1.EMAIL;TYPE=work:ana@x.\r\n cl\r\nORG:Andes;\r\nEND:VCARD\r\nBEGIN:VCARD\r\nFN:Sin correo\r\nEND:VCARD");
        assert_eq!((v.len(), v[0].correo.as_str(), v[0].empresa.as_str()), (1, "ana@x.cl", "Andes"));
        let v = leer_contactos("First Name,Last Name,E-mail 1 - Value,Organization Name\nAna,\"Soto, R.\",ana@x.cl,\"A \"\"B\"\"\"\n,,nadie,\n");
        assert_eq!((v.len(), v[0].nombre.as_str(), v[0].empresa.as_str()), (1, "Ana Soto, R.", "A \"B\""));
        let c = |n: &str, m: &str| Contacto { nombre: n.into(), correo: m.into(), ..Default::default() };
        let g = repetidos(&[c("", "ana.soto+tienda@gmail.com"), c("Ana", "anasoto@googlemail.com"), c("Ana", "otra@x.cl"), c("Beto Paz", "b@x.cl"), c("beto paz", "b2@y.cl")]);
        assert_eq!(g.iter().map(Vec::len).collect::<Vec<_>>(), [2, 2]);
        assert!(automatico("no-reply@x.cl") && !automatico("norma@x.cl"));
    }
}

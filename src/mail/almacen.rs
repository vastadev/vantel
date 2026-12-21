//! Lo que Mail guarda en este equipo: una base SQLite y una carpeta de archivos, todo dentro de
//! `%APPDATA%\Vantel\mail`. Aqui se ejecutan las limpiezas. Nada de este archivo habla con un
//! servidor, y solo borra archivos que creo Mail dentro de su propia carpeta.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension, Row};

use super::imap::{Marcas, Remota};
use super::mime;
use super::modelo::*;
use super::oauth::dpapi;
use super::recomendacion::{edad, Senales};
use super::red::Res;
use super::retencion::{Clase, Elemento, Proteccion, Reglas, Uso};
use crate::i18n::tr;

pub(super) const ESQUEMA: &str = "
CREATE TABLE IF NOT EXISTS ajustes(clave TEXT PRIMARY KEY, valor TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS espacios(id INTEGER PRIMARY KEY, nombre TEXT NOT NULL);
INSERT OR IGNORE INTO espacios VALUES(1, '');
CREATE TABLE IF NOT EXISTS cuentas(id INTEGER PRIMARY KEY AUTOINCREMENT, espacio INTEGER NOT NULL, servicio TEXT NOT NULL, nombre TEXT NOT NULL,
  direccion TEXT NOT NULL, conexion TEXT NOT NULL, secreto BLOB, error TEXT NOT NULL DEFAULT '', sincronizada INTEGER NOT NULL DEFAULT 0, cursor TEXT NOT NULL DEFAULT '');
CREATE TABLE IF NOT EXISTS carpetas(id INTEGER PRIMARY KEY AUTOINCREMENT, cuenta INTEGER NOT NULL REFERENCES cuentas ON DELETE CASCADE, remoto TEXT NOT NULL,
  nombre TEXT NOT NULL, tipo INTEGER NOT NULL, uidvalidity INTEGER NOT NULL DEFAULT 0, ultimo INTEGER NOT NULL DEFAULT 0, cursor TEXT NOT NULL DEFAULT '', UNIQUE(cuenta, remoto));
CREATE TABLE IF NOT EXISTS mensajes(id INTEGER PRIMARY KEY AUTOINCREMENT, cuenta INTEGER NOT NULL, carpeta INTEGER NOT NULL REFERENCES carpetas ON DELETE CASCADE,
  remoto TEXT NOT NULL, msgid TEXT NOT NULL, refs TEXT NOT NULL, de_nombre TEXT NOT NULL, de_dir TEXT NOT NULL, responder_a TEXT NOT NULL, para TEXT NOT NULL, cc TEXT NOT NULL,
  asunto TEXT NOT NULL, vista TEXT NOT NULL, fecha INTEGER NOT NULL, leido INTEGER NOT NULL, importante INTEGER NOT NULL, fijado INTEGER NOT NULL DEFAULT 0, mio INTEGER NOT NULL,
  cuerpo TEXT NOT NULL, texto TEXT, html TEXT, n_ficha INTEGER NOT NULL, n_texto INTEGER NOT NULL DEFAULT 0, n_html INTEGER NOT NULL DEFAULT 0,
  acceso INTEGER NOT NULL DEFAULT 0, traido INTEGER NOT NULL DEFAULT 0, llego INTEGER NOT NULL, UNIQUE(carpeta, remoto));
CREATE INDEX IF NOT EXISTS i_fecha ON mensajes(carpeta, fecha DESC);
CREATE INDEX IF NOT EXISTS i_msgid ON mensajes(cuenta, msgid);
CREATE TABLE IF NOT EXISTS adjuntos(id INTEGER PRIMARY KEY AUTOINCREMENT, mensaje INTEGER NOT NULL REFERENCES mensajes ON DELETE CASCADE, parte TEXT NOT NULL, nombre TEXT NOT NULL,
  tipo TEXT NOT NULL, codif TEXT NOT NULL, tam INTEGER NOT NULL, archivo TEXT, ocupa INTEGER NOT NULL DEFAULT 0, descarga INTEGER NOT NULL DEFAULT 0,
  traido INTEGER NOT NULL DEFAULT 0, acceso INTEGER NOT NULL DEFAULT 0, motivo TEXT NOT NULL DEFAULT '');
CREATE INDEX IF NOT EXISTS i_adj ON adjuntos(mensaje);
CREATE TABLE IF NOT EXISTS temporales(id INTEGER PRIMARY KEY AUTOINCREMENT, cuenta INTEGER NOT NULL, mensaje INTEGER NOT NULL, ruta TEXT NOT NULL, bytes INTEGER NOT NULL, modificado INTEGER NOT NULL, creado INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS borradores(id INTEGER PRIMARY KEY AUTOINCREMENT, cuenta INTEGER NOT NULL, para TEXT, cc TEXT, cco TEXT, asunto TEXT, texto TEXT, adjuntos TEXT, responde_a TEXT, refs TEXT, error TEXT, fecha INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS accesos(fecha INTEGER NOT NULL, categoria TEXT NOT NULL, edad INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS uso(dia INTEGER PRIMARY KEY, consumo TEXT NOT NULL);
";

/// Lo que agrega Mail sobre la base de Connect. Toda base pasa por los dos pasos, asi una nueva y una
/// heredada quedan iguales.
const MAIL: &str = "
DELETE FROM cuentas WHERE servicio<>'correo';
ALTER TABLE cuentas ADD COLUMN pref TEXT NOT NULL DEFAULT '{}';
ALTER TABLE carpetas ADD COLUMN huella TEXT NOT NULL DEFAULT '';
ALTER TABLE mensajes ADD COLUMN hilo INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mensajes ADD COLUMN clave TEXT NOT NULL DEFAULT '';
ALTER TABLE mensajes ADD COLUMN orden INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mensajes ADD COLUMN cco TEXT NOT NULL DEFAULT '';
ALTER TABLE mensajes ADD COLUMN tam INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mensajes ADD COLUMN respondido INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mensajes ADD COLUMN pendiente INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mensajes ADD COLUMN recordar INTEGER NOT NULL DEFAULT 0;
ALTER TABLE mensajes ADD COLUMN pospuesto INTEGER NOT NULL DEFAULT 0;
UPDATE mensajes SET hilo=id, orden=fecha, clave=CASE WHEN msgid<>'' THEN msgid ELSE '#'||id END;
CREATE INDEX i_orden ON mensajes(carpeta, orden DESC);
CREATE INDEX i_hilo ON mensajes(hilo);
CREATE INDEX i_remoto ON mensajes(cuenta, remoto);
ALTER TABLE adjuntos ADD COLUMN cid TEXT NOT NULL DEFAULT '';
CREATE TABLE referencias(cuenta INTEGER NOT NULL REFERENCES cuentas ON DELETE CASCADE, msgid TEXT NOT NULL, hilo INTEGER NOT NULL, PRIMARY KEY(cuenta, msgid)) WITHOUT ROWID;
CREATE INDEX i_ref ON referencias(hilo);
CREATE TABLE etiquetas(id INTEGER PRIMARY KEY, cuenta INTEGER NOT NULL REFERENCES cuentas ON DELETE CASCADE, nombre TEXT NOT NULL, color INTEGER NOT NULL DEFAULT 0, remoto TEXT NOT NULL DEFAULT '', UNIQUE(cuenta, nombre));
CREATE TABLE mensaje_etiqueta(mensaje INTEGER NOT NULL REFERENCES mensajes ON DELETE CASCADE, etiqueta INTEGER NOT NULL REFERENCES etiquetas ON DELETE CASCADE, PRIMARY KEY(mensaje, etiqueta)) WITHOUT ROWID;
CREATE INDEX i_etq ON mensaje_etiqueta(etiqueta);
CREATE TABLE contactos(id INTEGER PRIMARY KEY, nombre TEXT NOT NULL, correo TEXT NOT NULL UNIQUE COLLATE NOCASE, empresa TEXT NOT NULL DEFAULT '', telefono TEXT NOT NULL DEFAULT '', notas TEXT NOT NULL DEFAULT '',
  favorito INTEGER NOT NULL DEFAULT 0, propio INTEGER NOT NULL DEFAULT 0, oculto INTEGER NOT NULL DEFAULT 0, veces INTEGER NOT NULL DEFAULT 0, ultimo INTEGER NOT NULL DEFAULT 0);
CREATE TABLE plantillas(id INTEGER PRIMARY KEY, nombre TEXT NOT NULL, asunto TEXT NOT NULL, cuerpo TEXT NOT NULL, rapida INTEGER NOT NULL);
CREATE TABLE firmas(id INTEGER PRIMARY KEY, nombre TEXT NOT NULL, cuenta INTEGER NOT NULL, cuerpo TEXT NOT NULL, imagen BLOB NOT NULL, enlace TEXT NOT NULL);
CREATE TABLE filtros(id INTEGER PRIMARY KEY, datos TEXT NOT NULL);
CREATE TABLE operaciones(id INTEGER PRIMARY KEY AUTOINCREMENT, cuenta INTEGER NOT NULL REFERENCES cuentas ON DELETE CASCADE, clase TEXT NOT NULL, mensaje INTEGER NOT NULL, carpeta INTEGER NOT NULL, remoto TEXT NOT NULL, dato TEXT NOT NULL, si INTEGER NOT NULL, intentos INTEGER NOT NULL DEFAULT 0, en_curso INTEGER NOT NULL DEFAULT 0);
CREATE INDEX i_ope ON operaciones(mensaje);
CREATE TABLE seguimientos(id INTEGER PRIMARY KEY, cuenta INTEGER NOT NULL REFERENCES cuentas ON DELETE CASCADE, msgid TEXT NOT NULL, asunto TEXT NOT NULL, para TEXT NOT NULL, vence INTEGER NOT NULL);
CREATE TABLE confiables(correo TEXT PRIMARY KEY COLLATE NOCASE) WITHOUT ROWID;
ALTER TABLE borradores ADD COLUMN cuerpo TEXT NOT NULL DEFAULT '';
ALTER TABLE borradores ADD COLUMN cita TEXT NOT NULL DEFAULT '';
ALTER TABLE borradores ADD COLUMN cita_de INTEGER NOT NULL DEFAULT 0;
ALTER TABLE borradores ADD COLUMN firma INTEGER NOT NULL DEFAULT 0;
ALTER TABLE borradores ADD COLUMN msgid TEXT NOT NULL DEFAULT '';
ALTER TABLE borradores ADD COLUMN estado INTEGER NOT NULL DEFAULT 0;
ALTER TABLE borradores ADD COLUMN enviar_en INTEGER NOT NULL DEFAULT 0;
ALTER TABLE borradores ADD COLUMN intentos INTEGER NOT NULL DEFAULT 0;
ALTER TABLE borradores ADD COLUMN tomado INTEGER NOT NULL DEFAULT 0;
ALTER TABLE borradores ADD COLUMN seguir INTEGER NOT NULL DEFAULT 0;
ALTER TABLE borradores ADD COLUMN remoto TEXT NOT NULL DEFAULT '';
ALTER TABLE borradores ADD COLUMN subido INTEGER NOT NULL DEFAULT 0;
CREATE VIRTUAL TABLE fts USING fts5(asunto, de, para, texto, content='', contentless_delete=1, tokenize='unicode61 remove_diacritics 2');
CREATE TRIGGER t_fts_mas AFTER INSERT ON mensajes BEGIN
  INSERT INTO fts(rowid, asunto, de, para, texto) VALUES(new.id, new.asunto, new.de_nombre||' '||new.de_dir, new.para||' '||new.cc, COALESCE(new.texto,''));
END;
CREATE TRIGGER t_fts_cambio AFTER UPDATE OF texto, asunto ON mensajes BEGIN
  DELETE FROM fts WHERE rowid=old.id;
  INSERT INTO fts(rowid, asunto, de, para, texto) VALUES(new.id, new.asunto, new.de_nombre||' '||new.de_dir, new.para||' '||new.cc, COALESCE(new.texto,''));
END;
CREATE TRIGGER t_fts_menos AFTER DELETE ON mensajes BEGIN
  DELETE FROM fts WHERE rowid=old.id;
END;
INSERT INTO fts(rowid, asunto, de, para, texto) SELECT id, asunto, de_nombre||' '||de_dir, para||' '||cc, COALESCE(texto,'') FROM mensajes;
";

pub struct Almacen {
    pub(super) c: Connection,
    pub dir: PathBuf,
}

/// Que mensajes mostrar.
#[derive(Clone, PartialEq, Debug)]
pub enum Filtro {
    /// Las carpetas de ese tipo de todas las cuentas.
    Tipo(Tipo),
    Carpeta(i64),
    SinLeer,
    Fijados,
    Importantes,
    Pendientes,
    Pospuestos,
    /// Por nombre: la misma etiqueta puede estar en varias cuentas.
    Etiqueta(String),
}

/// Los botones de filtro de la lista.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Rapidos {
    pub sin_leer: bool,
    pub importantes: bool,
    pub adjuntos: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Consulta {
    pub filtro: Filtro,
    /// None: todas las que participan en la bandeja unificada.
    pub cuentas: Option<Vec<i64>>,
    pub rapidos: Rapidos,
    pub busca: String,
    pub hilos: bool,
    pub max: usize,
}

pub(super) fn e(x: rusqlite::Error) -> String {
    x.to_string()
}

fn resumen(r: &Row) -> rusqlite::Result<Resumen> {
    let etiquetas: Option<String> = r.get(18)?;
    Ok(Resumen { id: r.get(0)?, cuenta: r.get(1)?, carpeta: r.get(2)?, hilo: r.get(3)?, cuantos: r.get(4)?, de: r.get(5)?, de_dir: r.get(6)?, para: r.get(7)?, asunto: r.get(8)?, vista: r.get(9)?, fecha: r.get(10)?, leido: r.get(11)?, importante: r.get(12)?, fijado: r.get(13)?, pendiente: r.get(14)?, respondido: r.get(15)?, mio: r.get(16)?, adjuntos: r.get(17)?, etiquetas: etiquetas.unwrap_or_default().split(',').filter_map(|x| x.parse().ok()).collect(), pospuesto: r.get(19)? })
}

fn modificado(p: &Path) -> i64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// ¿Otro programa tiene abierto el archivo? (No se puede abrir en exclusiva.)
pub fn en_uso(p: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    match std::fs::OpenOptions::new().read(true).write(true).share_mode(0).open(p) {
        Ok(_) => false,
        Err(e) => e.kind() != std::io::ErrorKind::NotFound,
    }
}

/// Un nombre que Windows acepta y que no puede salir de la carpeta.
pub fn nombre_seguro(n: &str) -> String {
    let t: String = mime::una_linea(n).chars().map(|c| if matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') { '_' } else { c }).collect();
    let t = t.trim_matches(['.', ' ']);
    let (base, ext) = t.rsplit_once('.').filter(|x| x.1.len() <= 12).unwrap_or((t, ""));
    let base: String = base.chars().take(100).collect();
    let base = base.trim_end_matches(['.', ' ']);
    // CON, NUL, COM1… son dispositivos, no archivos.
    let raiz = base.split('.').next().unwrap_or("").to_uppercase();
    let malo = base.is_empty() || ["CON", "PRN", "AUX", "NUL"].contains(&raiz.as_str()) || (raiz.len() == 4 && (raiz.starts_with("COM") || raiz.starts_with("LPT")));
    let base = if malo { format!("archivo_{base}") } else { base.to_string() };
    if ext.is_empty() { base } else { format!("{base}.{ext}") }
}

impl Almacen {
    pub fn abrir(dir: &Path) -> Res<Almacen> {
        for d in ["archivos", "temp", "salida"] {
            std::fs::create_dir_all(dir.join(d)).map_err(|x| x.to_string())?;
        }
        let c = Connection::open(dir.join("mail.db")).map_err(e)?;
        // `secure_delete`: lo que se limpia no queda escrito en las paginas libres del archivo.
        c.execute_batch("PRAGMA auto_vacuum=INCREMENTAL; PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON; PRAGMA temp_store=MEMORY;").map_err(e)?;
        let v: i64 = c.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(e)?;
        // La tarea de segundo plano puede estar escribiendo a la vez.
        let _ = c.busy_timeout(std::time::Duration::from_secs(8));
        if v > 2 {
            return Err(tr("Estos datos son de una versión más nueva de Vantel.").into());
        }
        if v < 2 {
            // Entero o nada: un corte a la mitad no deja la base a medias.
            let r = c.execute_batch("BEGIN IMMEDIATE").and_then(|_| c.execute_batch(ESQUEMA)).and_then(|_| c.execute_batch(MAIL)).and_then(|_| c.execute_batch("PRAGMA user_version=2; COMMIT"));
            if let Err(x) = r {
                let _ = c.execute_batch("ROLLBACK");
                return Err(e(x));
            }
        }
        Ok(Almacen { c, dir: dir.into() })
    }

    // ----------------------------------------------------------------------------------- cuentas

    pub fn cuentas(&self) -> Vec<Cuenta> {
        let f = || -> rusqlite::Result<Vec<Cuenta>> {
            let mut s = self.c.prepare_cached("SELECT id, espacio, pref, nombre, direccion, conexion, error, sincronizada, cursor FROM cuentas ORDER BY id")?;
            let v = s.query_map([], |r| Ok(Cuenta { id: r.get(0)?, espacio: r.get(1)?, pref: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default(), nombre: r.get(3)?, direccion: r.get(4)?, con: serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or_default(), error: r.get(6)?, sincronizada: r.get(7)?, cursor: r.get(8)? }))?.collect();
            v
        };
        f().unwrap_or_default()
    }
    pub fn cuenta(&self, id: i64) -> Option<Cuenta> {
        self.cuentas().into_iter().find(|c| c.id == id)
    }
    pub fn guardar_cuenta(&self, c: &Cuenta, s: Option<&Secreto>) -> Res<i64> {
        let con = serde_json::to_string(&c.con).map_err(|x| x.to_string())?;
        let pref = serde_json::to_string(&c.pref).map_err(|x| x.to_string())?;
        let id = if c.id == 0 {
            self.c.execute("INSERT INTO cuentas(espacio, servicio, nombre, direccion, conexion, pref) VALUES(?,'correo',?,?,?,?)", params![c.espacio, c.nombre, c.direccion, con, pref]).map_err(e)?;
            self.c.last_insert_rowid()
        } else {
            self.c.execute("UPDATE cuentas SET espacio=?, nombre=?, direccion=?, conexion=?, pref=? WHERE id=?", params![c.espacio, c.nombre, c.direccion, con, pref, c.id]).map_err(e)?;
            c.id
        };
        if let Some(s) = s {
            self.guardar_secreto(id, s)?;
        }
        Ok(id)
    }
    pub fn guardar_secreto(&self, id: i64, s: &Secreto) -> Res<()> {
        let b = serde_json::to_vec(s).ok().and_then(|b| dpapi(&b, true)).ok_or_else(|| tr("Windows no pudo cifrar la contraseña.").to_string())?;
        self.c.execute("UPDATE cuentas SET secreto=? WHERE id=?", params![b, id]).map_err(e).map(|_| ())
    }
    pub fn secreto(&self, id: i64) -> Option<Secreto> {
        let b: Vec<u8> = self.c.query_row("SELECT secreto FROM cuentas WHERE id=?", [id], |r| r.get(0)).ok()?;
        serde_json::from_slice(&dpapi(&b, false)?).ok()
    }
    pub fn estado_cuenta(&self, id: i64, error: &str) {
        let _ = self.c.execute("UPDATE cuentas SET error=?1, sincronizada=CASE WHEN ?1='' THEN ?2 ELSE sincronizada END WHERE id=?3", params![error, ahora(), id]);
    }
    pub fn fijar_cursor(&self, id: i64, cursor: &str) -> Res<()> {
        self.c.execute("UPDATE cuentas SET cursor=? WHERE id=?", params![cursor, id]).map_err(e).map(|_| ())
    }
    /// Quita la cuenta y sus copias de este equipo. En el servidor no cambia nada. Los borradores
    /// de la persona quedan, sin cuenta.
    pub fn borrar_cuenta(&self, id: i64) -> Res<()> {
        let v: Vec<String> = self.textos("SELECT archivo FROM adjuntos a JOIN mensajes m ON m.id=a.mensaje WHERE m.cuenta=? AND archivo IS NOT NULL", id);
        self.c.execute("DELETE FROM cuentas WHERE id=?", [id]).map_err(e)?;
        let _ = self.c.execute("UPDATE borradores SET cuenta=0, estado=0, remoto='' WHERE cuenta=?", [id]);
        v.iter().for_each(|a| self.borrar_archivo(a));
        let _ = self.c.execute_batch("PRAGMA incremental_vacuum");
        Ok(())
    }
    fn textos(&self, sql: &str, id: i64) -> Vec<String> {
        self.c.prepare(sql).and_then(|mut s| s.query_map([id], |r| r.get(0))?.collect()).unwrap_or_default()
    }

    pub fn espacios(&self) -> Vec<Espacio> {
        self.c.prepare_cached("SELECT id, nombre FROM espacios ORDER BY id").and_then(|mut s| s.query_map([], |r| Ok(Espacio { id: r.get(0)?, nombre: r.get(1)? }))?.collect()).unwrap_or_default()
    }
    pub fn guardar_espacio(&self, x: &Espacio) -> Res<()> {
        if x.id == 0 { self.c.execute("INSERT INTO espacios(nombre) VALUES(?)", [&x.nombre]) } else { self.c.execute("UPDATE espacios SET nombre=? WHERE id=?", params![x.nombre, x.id]) }.map_err(e).map(|_| ())
    }
    /// Sus cuentas pasan al primer espacio.
    pub fn borrar_espacio(&self, id: i64) -> Res<()> {
        if id == 1 {
            return Ok(());
        }
        self.c.execute("UPDATE cuentas SET espacio=1 WHERE espacio=?", [id]).map_err(e)?;
        self.c.execute("DELETE FROM espacios WHERE id=?", [id]).map_err(e).map(|_| ())
    }

    // ----------------------------------------------------------------------------------- carpetas

    pub fn carpetas(&self) -> Vec<Carpeta> {
        let f = || -> rusqlite::Result<Vec<Carpeta>> {
            let mut s = self.c.prepare_cached("SELECT c.id, c.cuenta, c.remoto, c.nombre, c.tipo, c.uidvalidity, c.ultimo, COALESCE(SUM(m.leido=0 AND m.mio=0 AND m.pospuesto=0),0), COUNT(m.id), c.huella FROM carpetas c LEFT JOIN mensajes m ON m.carpeta=c.id GROUP BY c.id ORDER BY c.tipo, c.nombre COLLATE NOCASE")?;
            let v = s.query_map([], |r| Ok(Carpeta { id: r.get(0)?, cuenta: r.get(1)?, remoto: r.get(2)?, nombre: r.get(3)?, tipo: Tipo::de(r.get(4)?), uidvalidity: r.get(5)?, ultimo: r.get(6)?, no_leidos: r.get(7)?, total: r.get(8)?, huella: r.get(9)? }))?.collect();
            v
        };
        f().unwrap_or_default()
    }
    pub fn carpeta(&self, id: i64) -> Option<Carpeta> {
        self.carpetas().into_iter().find(|c| c.id == id)
    }
    pub fn carpeta_tipo(&self, cuenta: i64, t: Tipo) -> Option<Carpeta> {
        self.carpetas().into_iter().find(|c| c.cuenta == cuenta && c.tipo == t)
    }
    /// Deja las carpetas como estan en el servidor. Las que ya no existen se quitan si no guardan
    /// nada fijado.
    pub fn fijar_carpetas(&self, cuenta: i64, v: &[Remota]) -> Res<()> {
        for r in v {
            self.c.execute("INSERT INTO carpetas(cuenta, remoto, nombre, tipo) VALUES(?,?,?,?) ON CONFLICT(cuenta, remoto) DO UPDATE SET nombre=excluded.nombre, tipo=excluded.tipo", params![cuenta, r.remoto, r.nombre, r.tipo.n()]).map_err(e)?;
        }
        for c in self.carpetas().iter().filter(|c| c.cuenta == cuenta && !v.iter().any(|r| r.remoto == c.remoto)) {
            self.vaciar_carpeta(c.id)?;
            self.c.execute("DELETE FROM carpetas WHERE id=?1 AND NOT EXISTS(SELECT 1 FROM mensajes WHERE carpeta=?1)", [c.id]).map_err(e)?;
        }
        Ok(())
    }
    pub fn fijar_huella(&self, id: i64, h: &str) {
        let _ = self.c.execute("UPDATE carpetas SET huella=? WHERE id=?", params![h, id]);
    }
    pub fn fijar_avance(&self, id: i64, uidvalidity: i64, ultimo: i64) -> Res<()> {
        self.c.execute("UPDATE carpetas SET uidvalidity=?, ultimo=MAX(ultimo, ?) WHERE id=?", params![uidvalidity, ultimo, id]).map_err(e).map(|_| ())
    }
    /// El servidor renumero la carpeta: lo que se conocia ya no calza. Lo fijado se conserva.
    pub fn reiniciar_carpeta(&self, id: i64) -> Res<()> {
        self.vaciar_carpeta(id)?;
        self.c.execute("UPDATE carpetas SET ultimo=0, uidvalidity=0, huella='' WHERE id=?", [id]).map_err(e).map(|_| ())
    }
    fn vaciar_carpeta(&self, id: i64) -> Res<()> {
        let v: Vec<i64> = self.c.prepare("SELECT id FROM mensajes WHERE carpeta=?").and_then(|mut s| s.query_map([id], |r| r.get(0))?.collect()).map_err(e)?;
        v.into_iter().try_for_each(|m| self.ya_no_esta(m))
    }

    // ----------------------------------------------------------------------------------- mensajes

    /// Guarda los mensajes nuevos. `pedidos`: los pidio la persona, asi que su plazo empieza ahora.
    pub fn insertar(&mut self, cuenta: i64, carpeta: i64, v: &[Nuevo], pedidos: bool) -> Res<Vec<i64>> {
        let t = self.c.transaction().map_err(e)?;
        let mut ids = Vec::new();
        for n in v {
            // La persona ya lo movio o borro aqui y el servidor todavia no se entera.
            if t.query_row("SELECT 1 FROM operaciones WHERE carpeta=? AND remoto=? AND clase IN ('mover','borrar')", params![carpeta, n.remoto], |_| Ok(())).is_ok() {
                continue;
            }
            let vista = n.texto.as_deref().map(mime::vista).unwrap_or_default();
            let cuerpo = serde_json::to_string(&n.cuerpo).unwrap_or_default();
            let ficha = 160 + [&n.remoto, &n.msgid, &n.refs, &n.de_nombre, &n.de_dir, &n.responder_a, &n.para, &n.cc, &n.asunto, &vista, &cuerpo].iter().map(|s| s.len()).sum::<usize>() + n.adjuntos.iter().map(|a| 80 + a.parte.len() + a.nombre.len()).sum::<usize>();
            let texto = n.texto.clone().map(mime::recortar);
            let hecho = t
                .execute(
                    "INSERT OR IGNORE INTO mensajes(cuenta, carpeta, remoto, msgid, refs, de_nombre, de_dir, responder_a, para, cc, asunto, vista, fecha, leido, importante, mio, cuerpo, texto, n_ficha, n_texto, traido, llego, cco, tam, respondido, orden) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
                    params![cuenta, carpeta, n.remoto, n.msgid, n.refs, n.de_nombre, n.de_dir, n.responder_a, n.para, n.cc, n.asunto, vista, n.fecha, n.leido, n.importante, n.mio, cuerpo, texto, ficha as i64, texto.as_ref().map_or(0, |t| t.len()) as i64, if pedidos { ahora() } else { 0 }, ahora(), n.cco, n.tam as i64, n.respondido, n.fecha],
                )
                .map_err(e)?;
            if hecho == 0 {
                continue;
            }
            let id = t.last_insert_rowid();
            let hilo = hilo_de(&t, cuenta, id, n)?;
            t.execute("UPDATE mensajes SET hilo=?1, clave=CASE WHEN msgid<>'' THEN msgid ELSE '#'||id END WHERE id=?2", params![hilo, id]).map_err(e)?;
            // Llego algo nuevo a una conversacion pospuesta: vuelve ya.
            if !n.mio && !pedidos {
                t.execute("UPDATE mensajes SET pospuesto=0 WHERE hilo=? AND pospuesto>0", [hilo]).map_err(e)?;
            }
            poner_etiquetas(&t, cuenta, id, &n.etiquetas)?;
            for a in &n.adjuntos {
                t.execute("INSERT INTO adjuntos(mensaje, parte, nombre, tipo, codif, tam, cid) VALUES(?,?,?,?,?,?,?)", params![id, a.parte, nombre_seguro(&a.nombre), a.tipo, a.codif, a.tam as i64, a.cid]).map_err(e)?;
            }
            ids.push(id);
        }
        t.commit().map_err(e)?;
        Ok(ids)
    }
    /// ¿La cuenta ya tiene este correo en otra carpeta? (Gmail muestra todo tambien en «Todos».)
    pub fn repetido(&self, cuenta: i64, carpeta: i64, msgid: &str) -> bool {
        !msgid.is_empty() && self.c.query_row("SELECT 1 FROM mensajes WHERE cuenta=? AND msgid=? AND carpeta<>? LIMIT 1", params![cuenta, msgid, carpeta], |_| Ok(())).is_ok()
    }
    /// Los numeros de los mensajes mas nuevos de la carpeta, para comparar con el servidor.
    pub fn recientes(&self, carpeta: i64, n: u32) -> Vec<i64> {
        let mut v: Vec<i64> = self.c.prepare_cached("SELECT CAST(remoto AS INTEGER) FROM mensajes WHERE carpeta=? AND CAST(remoto AS INTEGER)>0 ORDER BY CAST(remoto AS INTEGER) DESC LIMIT ?").and_then(|mut s| s.query_map(params![carpeta, n], |r| r.get(0))?.collect()).unwrap_or_default();
        v.sort_unstable();
        v
    }
    /// Pone al dia leidos e importantes, y quita los que la persona borro o movio en otra parte.
    pub fn comparar(&mut self, carpeta: i64, locales: &[i64], remotas: &[Marcas]) -> Res<bool> {
        let hay: HashMap<i64, &Marcas> = remotas.iter().map(|m| (m.uid, m)).collect();
        let mut cambio = false;
        let mut idos = Vec::new();
        {
            let t = self.c.transaction().map_err(e)?;
            for u in locales {
                match hay.get(u) {
                    Some(m) => {
                        // Lo que se cambio aqui y sigue en cola manda sobre lo que dice el servidor.
                        let id: Option<i64> = t.query_row("SELECT id FROM mensajes m WHERE carpeta=? AND remoto=? AND NOT EXISTS(SELECT 1 FROM operaciones o WHERE o.mensaje=m.id)", params![carpeta, u.to_string()], |r| r.get(0)).optional().map_err(e)?;
                        if let Some(id) = id {
                            cambio |= t.execute("UPDATE mensajes SET leido=?1, importante=?2, respondido=?3 WHERE id=?4 AND (leido<>?1 OR importante<>?2 OR respondido<>?3)", params![m.leido, m.importante, m.respondido, id]).map_err(e)? > 0;
                            let cuenta: i64 = t.query_row("SELECT cuenta FROM mensajes WHERE id=?", [id], |r| r.get(0)).map_err(e)?;
                            cambio |= poner_etiquetas(&t, cuenta, id, &m.etiquetas)?;
                        }
                    }
                    None => idos.extend(t.query_row("SELECT id FROM mensajes WHERE carpeta=? AND remoto=?", params![carpeta, u.to_string()], |r| r.get::<_, i64>(0)).optional().map_err(e)?),
                }
            }
            t.commit().map_err(e)?;
        }
        for id in &idos {
            self.ya_no_esta(*id)?;
        }
        Ok(cambio || !idos.is_empty())
    }
    /// El mensaje ya no existe en el servidor. Si esta fijado, la copia de este equipo queda.
    pub fn ya_no_esta(&self, id: i64) -> Res<()> {
        if self.c.execute("UPDATE mensajes SET remoto='local-' || id WHERE id=? AND fijado=1", [id]).map_err(e)? == 0 {
            self.quitar_mensaje(id)?;
        }
        Ok(())
    }
    pub(super) fn quitar_mensaje(&self, id: i64) -> Res<()> {
        let v = self.textos("SELECT archivo FROM adjuntos WHERE mensaje=? AND archivo IS NOT NULL", id);
        self.c.execute("DELETE FROM mensajes WHERE id=?", [id]).map_err(e)?;
        v.iter().for_each(|a| self.borrar_archivo(a));
        Ok(())
    }
    /// La lista que se ve. Con conversaciones, cada una es una fila con su ultimo mensaje.
    pub fn lista(&self, q: &Consulta) -> Vec<Resumen> {
        use rusqlite::types::Value;
        let mut p: Vec<Value> = Vec::new();
        let mut d: Vec<String> = Vec::new();
        let buscando = !q.busca.trim().is_empty();
        match &q.filtro {
            // Buscar desde la bandeja mira en todo menos la papelera y el spam, salvo que se pidan.
            Filtro::Tipo(Tipo::Entrada) if buscando => {
                if !super::busqueda::nombra_carpeta(&q.busca) {
                    d.push("m.carpeta IN (SELECT id FROM carpetas WHERE tipo NOT IN (4,5))".into());
                }
            }
            Filtro::Tipo(t) => d.push(format!("m.carpeta IN (SELECT id FROM carpetas WHERE tipo={})", t.n())),
            Filtro::Carpeta(c) => d.push(format!("m.carpeta={c}")),
            Filtro::SinLeer => d.push("m.leido=0 AND m.mio=0 AND m.carpeta IN (SELECT id FROM carpetas WHERE tipo NOT IN (2,4,5))".into()),
            Filtro::Fijados => d.push("m.fijado=1".into()),
            Filtro::Importantes => d.push("m.importante=1 AND m.carpeta IN (SELECT id FROM carpetas WHERE tipo<>4)".into()),
            Filtro::Pendientes => d.push("m.pendiente=1".into()),
            Filtro::Pospuestos => d.push("m.pospuesto>0".into()),
            Filtro::Etiqueta(n) => {
                d.push("m.id IN (SELECT x.mensaje FROM mensaje_etiqueta x JOIN etiquetas t ON t.id=x.etiqueta WHERE t.nombre=?)".into());
                p.push(Value::Text(n.clone()));
            }
        }
        if !buscando && !matches!(q.filtro, Filtro::Pospuestos | Filtro::Fijados | Filtro::Pendientes) {
            d.push("m.pospuesto=0".into());
        }
        // Un borrador que tambien esta aqui se muestra una sola vez, en los de este equipo.
        d.push("NOT (m.msgid<>'' AND m.carpeta IN (SELECT id FROM carpetas WHERE tipo=2) AND m.msgid IN (SELECT msgid FROM borradores))".into());
        if let Some(c) = &q.cuentas {
            d.push(format!("m.cuenta IN ({})", c.iter().map(i64::to_string).collect::<Vec<_>>().join(",")));
        }
        for (si, c) in [(q.rapidos.sin_leer, "m.leido=0"), (q.rapidos.importantes, "m.importante=1"), (q.rapidos.adjuntos, "EXISTS(SELECT 1 FROM adjuntos a WHERE a.mensaje=m.id AND a.cid='')")] {
            if si {
                d.push(c.into());
            }
        }
        if buscando {
            let (s, v) = super::busqueda::compilar(&q.busca);
            d.push(s);
            p.extend(v);
        }
        let arriba = if buscando { "" } else { "f>0 DESC, " };
        let sql = format!(
            "SELECT m.id, m.cuenta, m.carpeta, m.hilo, g.n, CASE WHEN m.de_nombre<>'' THEN m.de_nombre ELSE m.de_dir END, m.de_dir, m.para, m.asunto, m.vista, m.orden, g.s=0, g.i>0, g.f>0, g.p>0, m.respondido, m.mio,
             (SELECT COUNT(*) FROM adjuntos a WHERE a.mensaje=m.id AND a.cid=''), (SELECT group_concat(etiqueta) FROM mensaje_etiqueta x WHERE x.mensaje=m.id), m.pospuesto
             FROM (SELECT m.id id, COUNT(DISTINCT m.clave) n, SUM(m.leido=0) s, SUM(m.importante) i, SUM(m.fijado) f, SUM(m.pendiente) p, MAX(m.orden) o FROM mensajes m WHERE {} GROUP BY {} ORDER BY {arriba}o DESC, id DESC LIMIT {}) g JOIN mensajes m ON m.id=g.id ORDER BY {}g.o DESC, m.id DESC",
            d.join(" AND "),
            if q.hilos { "m.hilo" } else { "m.cuenta, m.clave" },
            q.max,
            if buscando { "" } else { "g.f>0 DESC, " },
        );
        let r: rusqlite::Result<Vec<Resumen>> = self.c.prepare_cached(&sql).and_then(|mut s| s.query_map(rusqlite::params_from_iter(p), resumen)?.collect());
        if let Err(x) = &r {
            crate::config::log(&format!("Mail, lista: {x}"));
        }
        r.unwrap_or_default()
    }
    /// Los mensajes de una conversacion, del mas viejo al mas nuevo y sin repetir. Los de la papelera
    /// y el spam solo se ven si se abrio desde ahi.
    pub fn hilo(&self, id: i64) -> Vec<i64> {
        self.c
            .prepare_cached("SELECT m.id FROM mensajes m JOIN carpetas c ON c.id=m.carpeta, (SELECT hilo, carpeta FROM mensajes WHERE id=?1) y WHERE m.hilo=y.hilo AND (c.tipo NOT IN (2,4,5) OR m.carpeta=y.carpeta)
                GROUP BY m.clave HAVING m.id=MAX(CASE WHEN m.id=?1 OR m.carpeta=y.carpeta THEN m.id ELSE 0 END) OR MAX(m.carpeta=y.carpeta)=0 ORDER BY m.fecha, m.id")
            .and_then(|mut s| s.query_map([id], |r| r.get(0))?.collect())
            .unwrap_or_default()
    }
    pub fn mensaje(&self, id: i64) -> Option<Mensaje> {
        let mut m = self
            .c
            .query_row("SELECT id, cuenta, carpeta, remoto, msgid, refs, de_nombre, de_dir, responder_a, para, cc, asunto, fecha, leido, importante, fijado, mio, texto, html, cuerpo, hilo, pendiente, recordar, cco, tam FROM mensajes WHERE id=?", [id], |r| {
                Ok(Mensaje { id: r.get(0)?, cuenta: r.get(1)?, carpeta: r.get(2)?, remoto: r.get(3)?, msgid: r.get(4)?, refs: r.get(5)?, de_nombre: r.get(6)?, de_dir: r.get(7)?, responder_a: r.get(8)?, para: r.get(9)?, cc: r.get(10)?, asunto: r.get(11)?, fecha: r.get(12)?, leido: r.get(13)?, importante: r.get(14)?, fijado: r.get(15)?, mio: r.get(16)?, texto: r.get(17)?, html: r.get(18)?, cuerpo: serde_json::from_str(&r.get::<_, String>(19)?).unwrap_or_default(), hilo: r.get(20)?, pendiente: r.get(21)?, recordar: r.get(22)?, cco: r.get(23)?, tam: r.get::<_, i64>(24)? as u64, ..Default::default() })
            })
            .ok()?;
        m.adjuntos = self.adjuntos("a.mensaje=?", id);
        m.etiquetas = self.c.prepare_cached("SELECT etiqueta FROM mensaje_etiqueta WHERE mensaje=?").and_then(|mut s| s.query_map([id], |r| r.get(0))?.collect()).unwrap_or_default();
        Some(m)
    }
    pub fn guardar_texto(&self, id: i64, texto: &str, html: Option<&str>, pedido: bool) -> Res<()> {
        self.c.execute("UPDATE mensajes SET texto=?1, n_texto=?2, html=COALESCE(?3, html), n_html=CASE WHEN ?3 IS NULL THEN n_html ELSE ?4 END, vista=?5, traido=CASE WHEN ?6 THEN ?7 ELSE traido END WHERE id=?8", params![texto, texto.len() as i64, html, html.map_or(0, |h| h.len()) as i64, mime::vista(texto), pedido, ahora(), id]).map_err(e).map(|_| ())
    }
    pub fn marcar(&self, id: i64, que: Marca, si: bool) -> Res<()> {
        let col = match que {
            Marca::Leido => "leido",
            Marca::Importante => "importante",
            Marca::Fijado => "fijado",
            Marca::Pendiente => "pendiente",
        };
        self.c.execute(&format!("UPDATE mensajes SET {col}=? WHERE id=?"), params![si, id]).map_err(e).map(|_| ())
    }
    /// Se abrio un mensaje: sirve para saber que se usa (y para aprender hasta donde se mira atras).
    pub fn tocar(&self, id: i64) {
        let t = ahora();
        let _ = self.c.execute("UPDATE mensajes SET acceso=? WHERE id=?", params![t, id]);
        if let Ok((tipo, fecha)) = self.c.query_row("SELECT c.tipo, m.fecha FROM mensajes m JOIN carpetas c ON c.id=m.carpeta WHERE m.id=?", [id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))) {
            self.anotar(Tipo::de(tipo).categoria(), edad(t, fecha));
        }
    }
    fn anotar(&self, c: Categoria, dias: u32) {
        let _ = self.c.execute("INSERT INTO accesos VALUES(?,?,?)", params![ahora(), serde_json::to_string(&c).unwrap_or_default(), dias]);
    }

    // ----------------------------------------------------------------------------------- adjuntos

    fn adjuntos(&self, donde: &str, id: i64) -> Vec<Adjunto> {
        self.c.prepare_cached(&format!("SELECT id, mensaje, parte, nombre, codif, tam, archivo, descarga, motivo, tipo, cid FROM adjuntos a WHERE {donde} ORDER BY id")).and_then(|mut s| s.query_map([id], |r| Ok(Adjunto { id: r.get(0)?, mensaje: r.get(1)?, parte: r.get(2)?, nombre: r.get(3)?, codif: r.get(4)?, tam: r.get::<_, i64>(5)? as u64, archivo: r.get(6)?, descarga: r.get(7)?, motivo: r.get(8)?, tipo: r.get(9)?, cid: r.get(10)? }))?.collect()).unwrap_or_default()
    }
    pub fn adjunto(&self, id: i64) -> Option<Adjunto> {
        self.adjuntos("a.id=?", id).pop()
    }
    /// Los nombres los pone Mail («a12.dat»): nunca una ruta que venga de un correo.
    pub fn ruta(&self, archivo: &str) -> Option<PathBuf> {
        let ok = archivo.strip_prefix('a').and_then(|a| a.strip_suffix(".dat")).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        ok.then(|| self.dir.join("archivos").join(archivo))
    }
    fn borrar_archivo(&self, archivo: &str) {
        if let Some(r) = self.ruta(archivo) {
            let _ = std::fs::remove_file(r);
        }
    }
    pub fn guardar_adjunto(&self, id: i64, datos: &[u8], descarga: bool) -> Res<PathBuf> {
        let n = format!("a{id}.dat");
        let r = self.ruta(&n).ok_or("?")?;
        // Primero completo en temporales y despues a su lugar: nunca queda uno a medias.
        let t = self.dir.join("temp").join(format!("{n}.parte"));
        std::fs::write(&t, datos).and_then(|_| std::fs::rename(&t, &r)).map_err(|x| {
            let _ = std::fs::remove_file(&t);
            x.to_string()
        })?;
        self.c.execute("UPDATE adjuntos SET archivo=?, ocupa=?, descarga=?, traido=?, acceso=?, motivo='' WHERE id=?", params![n, datos.len() as i64, descarga, ahora(), ahora(), id]).map_err(e)?;
        Ok(r)
    }
    pub fn a_descargas(&self, id: i64) {
        let _ = self.c.execute("UPDATE adjuntos SET descarga=1, traido=? WHERE id=?", params![ahora(), id]);
    }
    pub fn motivo(&self, id: i64, m: &str) {
        let _ = self.c.execute("UPDATE adjuntos SET motivo=? WHERE id=?", params![m, id]);
    }
    pub fn tocar_adjunto(&self, id: i64) {
        let _ = self.c.execute("UPDATE adjuntos SET acceso=? WHERE id=?", params![ahora(), id]);
        if let Ok(f) = self.c.query_row("SELECT m.fecha FROM adjuntos a JOIN mensajes m ON m.id=a.mensaje WHERE a.id=?", [id], |r| r.get(0)) {
            self.anotar(Categoria::Adjuntos, edad(ahora(), f));
        }
    }
    /// Escribe una copia para abrirla con otro programa, con su nombre de verdad.
    pub fn temporal(&self, cuenta: i64, mensaje: i64, nombre: &str, datos: &[u8]) -> Res<PathBuf> {
        let d = self.dir.join("temp").join(super::oauth::azar(9)?);
        std::fs::create_dir_all(&d).map_err(|x| x.to_string())?;
        let r = d.join(nombre_seguro(nombre));
        std::fs::write(&r, datos).map_err(|x| x.to_string())?;
        // Como lo hace un navegador: Windows avisa antes de ejecutar algo que vino de un correo.
        marcar_de_internet(&r);
        self.c.execute("INSERT INTO temporales(cuenta, mensaje, ruta, bytes, modificado, creado) VALUES(?,?,?,?,?,?)", params![cuenta, mensaje, r.to_string_lossy(), datos.len() as i64, modificado(&r), ahora()]).map_err(e)?;
        Ok(r)
    }

    // --------------------------------------------------------------------------------- borradores

    pub fn borradores(&self) -> Vec<Borrador> {
        self.c
            .prepare_cached("SELECT id, cuenta, para, cc, cco, asunto, texto, adjuntos, responde_a, refs, error, fecha, cuerpo, cita, cita_de, firma, msgid, estado, enviar_en, intentos, seguir, remoto, subido FROM borradores ORDER BY fecha DESC")
            .and_then(|mut s| {
                s.query_map([], |r| {
                    let texto: String = r.get(6)?;
                    Ok(Borrador { id: r.get(0)?, cuenta: r.get(1)?, para: r.get(2)?, cc: r.get(3)?, cco: r.get(4)?, asunto: r.get(5)?, adjuntos: serde_json::from_str(&r.get::<_, String>(7)?).unwrap_or_default(), responde_a: r.get(8)?, refs: r.get(9)?, error: r.get(10)?, fecha: r.get(11)?, cuerpo: serde_json::from_str(&r.get::<_, String>(12)?).unwrap_or_else(|_| super::rico::Rico::de_texto(&texto)), cita: r.get(13)?, cita_de: r.get(14)?, firma: r.get(15)?, msgid: r.get(16)?, // Pedido y todavia sin armar ya cuenta como en la salida.
                        estado: Salida::de(r.get::<_, i64>(17)?.max((r.get::<_, i64>(18)? > 0) as i64)), enviar_en: r.get(18)?, intentos: r.get(19)?, seguir: r.get(20)?, remoto: r.get(21)?, subido: r.get(22)? })
                })?
                .collect()
            })
            .unwrap_or_default()
    }
    pub fn borrador(&self, id: i64) -> Option<Borrador> {
        self.borradores().into_iter().find(|b| b.id == id)
    }
    /// Guarda lo que escribio la persona. El estado del envio y la copia del servidor se tocan aparte.
    pub fn guardar_borrador(&self, b: &Borrador) -> Res<i64> {
        let adj = serde_json::to_string(&b.adjuntos).unwrap_or_default();
        let cuerpo = serde_json::to_string(&b.cuerpo).unwrap_or_default();
        let msgid = if b.msgid.is_empty() { format!("{}@vantel.mail", super::oauth::azar(18)?) } else { b.msgid.clone() };
        let v = params![b.cuenta, b.para, b.cc, b.cco, b.asunto, b.cuerpo.texto, adj, b.responde_a, b.refs, b.error, ahora(), cuerpo, b.cita, b.cita_de, b.firma, msgid, b.seguir, b.id];
        if b.id != 0 {
            let n = self.c.execute("UPDATE borradores SET cuenta=?1, para=?2, cc=?3, cco=?4, asunto=?5, texto=?6, adjuntos=?7, responde_a=?8, refs=?9, error=?10, fecha=?11, cuerpo=?12, cita=?13, cita_de=?14, firma=?15, msgid=?16, seguir=?17 WHERE id=?18 AND estado=0", v).map_err(e)?;
            if n == 0 {
                return Err(tr("Este correo ya está en la salida. Cancela el envío para editarlo.").into());
            }
            return Ok(b.id);
        }
        self.c.execute("INSERT INTO borradores(cuenta, para, cc, cco, asunto, texto, adjuntos, responde_a, refs, error, fecha, cuerpo, cita, cita_de, firma, msgid, seguir) SELECT ?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17 WHERE ?18=0", v).map_err(e)?;
        let id = self.c.last_insert_rowid();
        if !b.remoto.is_empty() {
            self.borrador_subido(id, &b.remoto, ahora());
        }
        Ok(id)
    }
    /// Se envio, o la persona lo descarto.
    pub fn borrar_borrador(&self, id: i64) -> Res<()> {
        let _ = std::fs::remove_file(self.sobre(id));
        self.c.execute("DELETE FROM borradores WHERE id=?", [id]).map_err(e).map(|_| ())
    }

    // ----------------------------------------------------------------------------- almacenamiento

    pub fn reglas(&self) -> Reglas {
        self.c.query_row("SELECT valor FROM ajustes WHERE clave='reglas'", [], |r| r.get::<_, String>(0)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }
    pub fn guardar_reglas(&self, r: &Reglas) -> Res<()> {
        self.c.execute("INSERT OR REPLACE INTO ajustes VALUES('reglas', ?)", [serde_json::to_string(r).map_err(|x| x.to_string())?]).map_err(e).map(|_| ())
    }

    /// Lo que ocupa cada carpeta de cada cuenta.
    pub fn usos(&self) -> Vec<Uso> {
        let mut v: Vec<Uso> = Vec::new();
        let mut leer = |sql: &str, fija: Option<Categoria>| {
            let Ok(mut s) = self.c.prepare_cached(sql) else { return };
            let Ok(f) = s.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, i64>(5)?))) else { return };
            for (espacio, cuenta, carpeta, tipo, bytes, items) in f.flatten().filter(|x| x.5 > 0) {
                v.push(Uso { espacio, cuenta, carpeta, categoria: fija.unwrap_or(Tipo::de(tipo).categoria()), bytes: bytes as u64, items: items as u32 });
            }
        };
        const DE: &str = "FROM mensajes m JOIN carpetas c ON c.id=m.carpeta JOIN cuentas u ON u.id=m.cuenta";
        leer(&format!("SELECT u.espacio, u.id, c.id, c.tipo, SUM(m.n_ficha+m.n_texto), COUNT(*) {DE} GROUP BY c.id"), None);
        leer(&format!("SELECT u.espacio, u.id, c.id, c.tipo, SUM(m.n_html), SUM(m.n_html>0) {DE} GROUP BY c.id"), Some(Categoria::Cache));
        for (d, k) in [(0, Categoria::Adjuntos), (1, Categoria::Descargas)] {
            leer(&format!("SELECT u.espacio, u.id, c.id, c.tipo, SUM(a.ocupa), COUNT(*) {DE} JOIN adjuntos a ON a.mensaje=m.id WHERE a.archivo IS NOT NULL AND a.descarga={d} GROUP BY c.id"), Some(k));
        }
        leer("SELECT COALESCE(u.espacio,0), t.cuenta, 0, 0, SUM(t.bytes), COUNT(*) FROM temporales t LEFT JOIN cuentas u ON u.id=t.cuenta GROUP BY t.cuenta", Some(Categoria::Temporales));
        leer("SELECT COALESCE(u.espacio,0), b.cuenta, 0, 0, SUM(LENGTH(b.texto)+LENGTH(b.asunto)+LENGTH(b.para)+100), COUNT(*) FROM borradores b LEFT JOIN cuentas u ON u.id=b.cuenta GROUP BY b.cuenta", Some(Categoria::Borradores));
        v
    }
    /// Lo que de verdad ocupa en el disco (la base guarda ademas indices y paginas libres).
    pub fn en_disco(&self) -> u64 {
        crate::explorador::datos::tamano_carpeta(&self.dir, &std::sync::atomic::AtomicBool::new(false))
    }

    /// Todo lo que se podria limpiar, con sus protecciones. `abiertos`: mensajes a la vista.
    pub fn elementos(&self, abiertos: &HashSet<i64>) -> Res<Vec<Elemento>> {
        let mut v = Vec::new();
        let espacios: HashMap<i64, i64> = self.cuentas().iter().map(|c| (c.id, c.espacio)).collect();
        let mut prot: HashMap<i64, Option<Proteccion>> = HashMap::new();
        let mut s = self.c.prepare_cached("SELECT m.id, m.cuenta, m.carpeta, c.tipo, MAX(m.fecha, m.traido), m.acceso, m.leido, m.importante, m.fijado, m.n_ficha, m.n_texto, m.n_html, m.remoto LIKE 'local-%' OR EXISTS(SELECT 1 FROM operaciones o WHERE o.mensaje=m.id) FROM mensajes m JOIN carpetas c ON c.id=m.carpeta").map_err(e)?;
        let mut f = s.query([]).map_err(e)?;
        while let Some(r) = f.next().map_err(e)? {
            let g = |i: usize| r.get::<_, i64>(i).unwrap_or(0);
            let (id, cuenta, tipo) = (g(0), g(1), Tipo::de(g(3)));
            let espacio = espacios.get(&cuenta).copied().unwrap_or(0);
            let proteccion = if tipo == Tipo::Borradores {
                Some(Proteccion::Borrador)
            } else if g(8) != 0 {
                Some(Proteccion::Fijado)
            } else if g(7) != 0 {
                Some(Proteccion::Importante)
            } else {
                abiertos.contains(&id).then_some(Proteccion::EnUso)
            };
            prot.insert(id, proteccion);
            let perdido = g(12) != 0;
            let b = Elemento { id, clase: Clase::Ficha, mensaje: id, espacio, cuenta, carpeta: g(2), categoria: tipo.categoria(), bytes: g(9) as u64, fecha: g(4), acceso: g(5), sin_leer: g(6) == 0, proteccion, recuperable: !perdido };
            if g(10) > 0 {
                v.push(Elemento { clase: Clase::Texto, bytes: g(10) as u64, recuperable: !perdido, ..b.clone() });
            }
            if g(11) > 0 {
                v.push(Elemento { clase: Clase::Html, categoria: Categoria::Cache, bytes: g(11) as u64, recuperable: !perdido, ..b.clone() });
            }
            v.push(b);
        }
        drop(f);
        let mut s = self.c.prepare_cached("SELECT a.id, a.mensaje, m.cuenta, m.carpeta, a.descarga, a.ocupa, a.traido, a.acceso, a.archivo, m.leido, m.remoto LIKE 'local-%' FROM adjuntos a JOIN mensajes m ON m.id=a.mensaje WHERE a.archivo IS NOT NULL").map_err(e)?;
        let mut f = s.query([]).map_err(e)?;
        while let Some(r) = f.next().map_err(e)? {
            let g = |i: usize| r.get::<_, i64>(i).unwrap_or(0);
            let archivo: String = r.get(8).map_err(e)?;
            let mut proteccion = prot.get(&g(1)).copied().flatten();
            if proteccion.is_none() && self.ruta(&archivo).is_some_and(|p| en_uso(&p)) {
                proteccion = Some(Proteccion::EnUso);
            }
            v.push(Elemento { id: g(0), clase: Clase::Archivo, mensaje: g(1), espacio: espacios.get(&g(2)).copied().unwrap_or(0), cuenta: g(2), carpeta: g(3), categoria: if g(4) != 0 { Categoria::Descargas } else { Categoria::Adjuntos }, bytes: g(5) as u64, fecha: g(6), acceso: g(7), sin_leer: g(9) == 0, proteccion, recuperable: g(10) == 0 });
        }
        drop(f);
        let mut s = self.c.prepare_cached("SELECT id, cuenta, ruta, bytes, modificado, creado, mensaje FROM temporales").map_err(e)?;
        let mut f = s.query([]).map_err(e)?;
        while let Some(r) = f.next().map_err(e)? {
            let g = |i: usize| r.get::<_, i64>(i).unwrap_or(0);
            let ruta = PathBuf::from(r.get::<_, String>(2).map_err(e)?);
            let proteccion = if !ruta.exists() {
                None
            } else if modificado(&ruta) != g(4) {
                Some(Proteccion::Editado)
            } else {
                (en_uso(&ruta) || abiertos.contains(&g(6))).then_some(Proteccion::EnUso)
            };
            v.push(Elemento { id: g(0), clase: Clase::Temporal, mensaje: 0, espacio: espacios.get(&g(1)).copied().unwrap_or(0), cuenta: g(1), carpeta: 0, categoria: Categoria::Temporales, bytes: g(3) as u64, fecha: g(5), acceso: 0, sin_leer: false, proteccion, recuperable: true });
        }
        Ok(v)
    }

    /// Ejecuta una limpieza. Vuelve a mirar las protecciones: entre el plan y esto pudo fijarse algo.
    /// Devuelve cuantos bytes se liberaron.
    pub fn limpiar(&mut self, quitar: &[&Elemento], abiertos: &HashSet<i64>) -> Res<u64> {
        let mut libre = 0;
        let mut archivos = Vec::new();
        let mut temp = Vec::new();
        // Las fichas al final: al quitarlas se van tambien sus adjuntos.
        let mut v: Vec<&&Elemento> = quitar.iter().collect();
        v.sort_by_key(|x| x.clase == Clase::Ficha);
        const OK: &str = "fijado=0 AND importante=0 AND carpeta NOT IN (SELECT id FROM carpetas WHERE tipo=2)";
        let t = self.c.transaction().map_err(e)?;
        for x in v {
            if x.proteccion.is_some() || (x.mensaje != 0 && abiertos.contains(&x.mensaje)) {
                continue;
            }
            let n = match x.clase {
                Clase::Texto => t.execute(&format!("UPDATE mensajes SET texto=NULL, n_texto=0 WHERE id=? AND {OK}"), [x.id]),
                Clase::Html => t.execute(&format!("UPDATE mensajes SET html=NULL, n_html=0 WHERE id=? AND {OK}"), [x.id]),
                Clase::Ficha => {
                    // Si algo suyo se salvo (por ejemplo, un adjunto abierto recien), el mensaje se queda.
                    t.execute(&format!("DELETE FROM mensajes WHERE id=?1 AND {OK} AND NOT EXISTS(SELECT 1 FROM adjuntos WHERE mensaje=?1 AND archivo IS NOT NULL)"), [x.id])
                }
                Clase::Archivo => {
                    let a: Option<String> = t.query_row(&format!("SELECT a.archivo FROM adjuntos a JOIN mensajes m ON m.id=a.mensaje WHERE a.id=? AND m.{}", OK.replace("importante", "m.importante").replace("carpeta NOT", "m.carpeta NOT")), [x.id], |r| r.get(0)).optional().map_err(e)?.flatten();
                    match a {
                        Some(a) => {
                            archivos.push(a);
                            t.execute("UPDATE adjuntos SET archivo=NULL, ocupa=0, descarga=0 WHERE id=?", [x.id])
                        }
                        None => Ok(0),
                    }
                }
                Clase::Temporal => {
                    temp.extend(t.query_row("SELECT ruta FROM temporales WHERE id=?", [x.id], |r| r.get::<_, String>(0)).optional().map_err(e)?);
                    t.execute("DELETE FROM temporales WHERE id=?", [x.id])
                }
            }
            .map_err(e)?;
            if n > 0 {
                libre += x.bytes;
            }
        }
        t.commit().map_err(e)?;
        archivos.iter().for_each(|a| self.borrar_archivo(a));
        let raiz = self.dir.join("temp");
        for r in temp.iter().map(PathBuf::from) {
            // Solo dentro de la carpeta de temporales de Mail, y su carpeta si queda vacia.
            if r.parent().and_then(Path::parent) == Some(raiz.as_path()) {
                let _ = std::fs::remove_file(&r);
                let _ = r.parent().map(std::fs::remove_dir);
            }
        }
        let _ = self.c.execute_batch("PRAGMA incremental_vacuum; PRAGMA wal_checkpoint(TRUNCATE);");
        Ok(libre)
    }

    /// Restos de descargas que se cortaron: nadie los puede estar usando al abrir.
    pub fn quitar_a_medias(&self) {
        for x in std::fs::read_dir(self.dir.join("temp")).into_iter().flatten().flatten() {
            if x.file_name().to_string_lossy().ends_with(".dat.parte") {
                let _ = std::fs::remove_file(x.path());
            }
        }
    }

    // --------------------------------------------------------------------------------- mediciones

    /// Una vez al dia: cuanto ocupa cada carpeta. Guarda 90 dias.
    pub fn medir(&self) {
        let hoy = ahora() / DIA;
        let mut m: BTreeMap<Categoria, u64> = BTreeMap::new();
        for u in self.usos() {
            *m.entry(u.categoria).or_default() += u.bytes;
        }
        let _ = self.c.execute("INSERT OR REPLACE INTO uso VALUES(?,?)", params![hoy, serde_json::to_string(&m).unwrap_or_default()]);
        let _ = self.c.execute("DELETE FROM uso WHERE dia<?", [hoy - 90]);
        let _ = self.c.execute("DELETE FROM accesos WHERE fecha<?", [ahora() - 90 * DIA]);
    }

    pub fn senales(&self, disco: (u64, u64)) -> Senales {
        let t = ahora();
        let uno = |sql: &str, p: i64| self.c.query_row(sql, [p], |r| r.get::<_, Option<f64>>(0)).ok().flatten().unwrap_or(0.0);
        let mut s = Senales { disco_libre: disco.0, disco_total: disco.1, cuentas: self.cuentas().len(), ..Default::default() };
        s.mensajes = uno("SELECT CAST(COUNT(*) AS REAL) FROM mensajes WHERE ?<>0", 1) as u64;
        s.adjunto_medio = uno("SELECT AVG(tam) FROM adjuntos WHERE tam>?", 0) as u64;
        // Por la fecha del mensaje: la primera sincronizacion trae de golpe meses de correo.
        let primero = uno("SELECT CAST(MIN(fecha) AS REAL) FROM mensajes WHERE fecha>?", t - 30 * DIA) as i64;
        if primero > 0 {
            let dias = ((t - primero) as f64 / DIA as f64).max(1.0);
            s.por_dia = uno("SELECT CAST(COUNT(*) AS REAL) FROM mensajes WHERE fecha>?", t - 30 * DIA) / dias;
        }
        let p90: Option<i64> = self.c.query_row("SELECT fecha FROM mensajes ORDER BY fecha LIMIT 1 OFFSET (SELECT COUNT(*)/10 FROM mensajes)", [], |r| r.get(0)).ok();
        s.antiguedad_p90 = p90.map_or(0, |f| edad(t, f));
        for u in self.usos() {
            *s.consumo.entry(u.categoria).or_default() += u.bytes;
        }
        let dias: Vec<(i64, BTreeMap<Categoria, u64>)> = self.c.prepare("SELECT dia, consumo FROM uso ORDER BY dia").and_then(|mut q| q.query_map([], |r| Ok((r.get(0)?, serde_json::from_str(&r.get::<_, String>(1)?).unwrap_or_default())))?.collect()).unwrap_or_default();
        let hoy = t / DIA;
        s.dias_de_uso = dias.iter().filter(|d| d.0 > hoy - 30).count() as u32;
        s.dias_midiendo = dias.first().map_or(0, |d| (hoy - d.0 + 1) as u32);
        if let (Some(a), Some(b)) = (dias.first(), dias.last()) {
            // Con menos de una semana el promedio lo domina la primera sincronizacion.
            if b.0 - a.0 >= 7 {
                for (c, n) in &b.1 {
                    let antes = a.1.get(c).copied().unwrap_or(0);
                    s.crecimiento.insert(*c, n.saturating_sub(antes) as f64 / (b.0 - a.0) as f64);
                }
            }
        }
        if let Ok(mut q) = self.c.prepare("SELECT categoria, edad FROM accesos ORDER BY fecha DESC LIMIT 5000") {
            if let Ok(f) = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, u32>(1)?))) {
                for (c, d) in f.flatten() {
                    if let Ok(c) = serde_json::from_str(&c) {
                        s.accesos.entry(c).or_default().push(d);
                    }
                }
            }
        }
        s
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Marca {
    Leido,
    Importante,
    Fijado,
    /// Por hacer. Como fijar, es solo de este equipo.
    Pendiente,
}

/// La marca de «viene de internet» que ponen los navegadores (zona 3).
pub fn marcar_de_internet(r: &Path) {
    let mut n = r.as_os_str().to_owned();
    n.push(":Zone.Identifier");
    let _ = std::fs::write(PathBuf::from(n), "[ZoneTransfer]\r\nZoneId=3\r\n");
}

/// (libre, total) del disco donde esta la carpeta.
pub fn disco(dir: &Path) -> (u64, u64) {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let (mut libre, mut total) = (0u64, 0u64);
    let _ = unsafe { GetDiskFreeSpaceExW(&HSTRING::from(dir.as_os_str()), Some(&mut libre), Some(&mut total), None) };
    (libre, total)
}

/// La conversacion de un mensaje nuevo. Primero la que diga el proveedor; si no, la que comparta
/// alguna referencia. Si el mensaje une dos que estaban separadas, quedan como una.
fn hilo_de(t: &Connection, cuenta: i64, id: i64, n: &Nuevo) -> Res<i64> {
    let propio = (!n.hilo.is_empty()).then(|| format!("hilo:{}", n.hilo));
    let claves: Vec<String> = match propio {
        Some(p) => vec![p],
        None => n.refs.split_whitespace().chain([n.msgid.as_str()]).filter(|x| !x.is_empty()).map(str::to_string).collect(),
    };
    let mut hilos: Vec<i64> = Vec::new();
    for k in &claves {
        let h: Option<i64> = t.query_row("SELECT hilo FROM referencias WHERE cuenta=? AND msgid=?", params![cuenta, k], |r| r.get(0)).optional().map_err(e)?;
        hilos.extend(h.filter(|h| !hilos.contains(h)));
    }
    let h = hilos.iter().copied().min().unwrap_or(id);
    for otro in hilos.iter().filter(|x| **x != h) {
        t.execute("UPDATE mensajes SET hilo=? WHERE hilo=?", params![h, otro]).map_err(e)?;
        t.execute("UPDATE referencias SET hilo=? WHERE hilo=?", params![h, otro]).map_err(e)?;
    }
    for k in &claves {
        t.execute("INSERT OR REPLACE INTO referencias VALUES(?,?,?)", params![cuenta, k, h]).map_err(e)?;
    }
    Ok(h)
}

/// Deja un mensaje con las etiquetas que dice el servidor. Las que solo existen aqui no se tocan.
pub(super) fn poner_etiquetas(t: &Connection, cuenta: i64, id: i64, v: &[String]) -> Res<bool> {
    let mut hay = Vec::new();
    for r in v {
        let ya: Option<i64> = t.query_row("SELECT id FROM etiquetas WHERE cuenta=? AND remoto=? COLLATE NOCASE", params![cuenta, r], |x| x.get(0)).optional().map_err(e)?;
        hay.push(match ya {
            Some(i) => i,
            None => {
                let color = r.bytes().fold(0u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32)) % 8;
                t.execute("INSERT INTO etiquetas(cuenta, nombre, color, remoto) VALUES(?1,?2,?3,?4) ON CONFLICT(cuenta, nombre) DO UPDATE SET remoto=excluded.remoto", params![cuenta, super::imap::utf7(r), color, r]).map_err(e)?;
                t.query_row("SELECT id FROM etiquetas WHERE cuenta=? AND remoto=?", params![cuenta, r], |x| x.get(0)).map_err(e)?
            }
        });
    }
    let lista = hay.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let mut n = t.execute(&format!("DELETE FROM mensaje_etiqueta WHERE mensaje=? AND etiqueta NOT IN ({lista}) AND etiqueta IN (SELECT id FROM etiquetas WHERE remoto<>'')"), [id]).map_err(e)?;
    for x in &hay {
        n += t.execute("INSERT OR IGNORE INTO mensaje_etiqueta VALUES(?,?)", params![id, x]).map_err(e)?;
    }
    Ok(n > 0)
}

/// La primera vez trae los datos de Vantel Connect. Se copian: los originales quedan donde estaban.
pub fn heredar(raiz: &Path) -> Res<()> {
    let (de, a) = (raiz.join("connect"), raiz.join("mail"));
    if a.join("mail.db").exists() || !de.join("connect.db").exists() {
        return Ok(());
    }
    std::fs::create_dir_all(a.join("archivos")).map_err(|x| x.to_string())?;
    let c = Connection::open(de.join("connect.db")).map_err(e)?;
    let t = a.join("heredando.db");
    let _ = std::fs::remove_file(&t);
    c.execute("VACUUM INTO ?", [t.to_string_lossy()]).map_err(e)?;
    for x in std::fs::read_dir(de.join("archivos")).into_iter().flatten().flatten() {
        std::fs::copy(x.path(), a.join("archivos").join(x.file_name())).map_err(|x| x.to_string())?;
    }
    std::fs::rename(t, a.join("mail.db")).map_err(|x| x.to_string())
}

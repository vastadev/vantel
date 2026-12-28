//! Los tipos de Vantel Mail: cuentas, carpetas, mensajes, borradores y preferencias.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::rico::Rico;
use crate::i18n::tr;

/// Con que protocolo se habla con el proveedor.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Protocolo {
    #[default]
    Imap,
    Jmap,
}

/// Con quien se inicia sesion por OAuth 2.0. Los demas entran con contraseña.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Emisor {
    #[default]
    Microsoft,
    Google,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Cifrado {
    /// TLS desde el primer byte (993, 465).
    #[default]
    Tls,
    /// Empieza en claro y sube a TLS (143, 587).
    StartTls,
    /// Sin cifrar: solo se acepta hacia este mismo equipo (por ejemplo Proton Mail Bridge).
    Ninguno,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Servidor {
    pub host: String,
    pub puerto: u16,
    pub cifrado: Cifrado,
}

/// Lo que hace falta para conectarse, sin secretos (esos van cifrados aparte).
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Conexion {
    pub protocolo: Protocolo,
    pub imap: Servidor,
    pub smtp: Servidor,
    /// Direccion de la sesion JMAP («https://api.fastmail.com/jmap/session»).
    pub jmap: String,
    pub usuario: String,
    /// Inicia sesion con OAuth 2.0 en vez de contraseña.
    pub oauth: bool,
    pub emisor: Emisor,
    /// Id de cliente de OAuth, si la persona usa el suyo.
    pub cliente_id: String,
    /// Google pide tambien este dato a las apps de escritorio (no es confidencial).
    pub cliente_secreto: String,
}

/// Contraseña o credencial de una cuenta. Se guarda cifrada con DPAPI.
#[derive(Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Secreto {
    pub clave: String,
    /// OAuth: credencial de acceso, la de renovacion y cuando vence (segundos desde 1970).
    pub acceso: String,
    pub renovar: String,
    pub expira: i64,
}

// Para que una clave nunca termine en un registro por un `{:?}` distraido.
impl std::fmt::Debug for Secreto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secreto(…)")
    }
}

/// Lo que se elige para cada cuenta.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferencias {
    /// Tono (0 a 7) con que se reconoce la cuenta en las listas.
    pub color: u8,
    /// Participa en la bandeja unificada.
    pub unificada: bool,
    pub avisar: bool,
    /// Avisa al momento (IMAP IDLE) mientras la ventana esta abierta.
    pub instantaneo: bool,
    /// Cada cuantos minutos se revisa.
    pub cada: u32,
    /// Guarda los borradores tambien en el servidor.
    pub subir_borradores: bool,
    pub firma_nuevo: i64,
    pub firma_respuesta: i64,
}

impl Default for Preferencias {
    fn default() -> Self {
        Preferencias { color: 0, unificada: true, avisar: true, instantaneo: true, cada: 5, subir_borradores: true, firma_nuevo: 0, firma_respuesta: 0 }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Cuenta {
    pub id: i64,
    pub espacio: i64,
    pub nombre: String,
    pub direccion: String,
    pub con: Conexion,
    pub pref: Preferencias,
    /// Ultimo problema al conectarse.
    pub error: String,
    /// Ultima sincronizacion completa.
    pub sincronizada: i64,
    /// Hasta donde se leyo (JMAP: el estado de los mensajes).
    pub cursor: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Espacio {
    pub id: i64,
    pub nombre: String,
}

/// El numero se guarda en la base: no cambiar el orden. (El 7 eran las conversaciones de Connect.)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, PartialOrd, Ord, Hash)]
pub enum Tipo {
    Entrada,
    Enviados,
    Borradores,
    Archivados,
    Papelera,
    Spam,
    Otra,
}

impl Tipo {
    pub const TODOS: [Tipo; 7] = [Tipo::Entrada, Tipo::Enviados, Tipo::Borradores, Tipo::Archivados, Tipo::Papelera, Tipo::Spam, Tipo::Otra];
    pub fn n(self) -> i64 {
        self as i64
    }
    pub fn de(n: i64) -> Tipo {
        Self::TODOS.get(n as usize).copied().unwrap_or(Tipo::Otra)
    }
    pub fn categoria(self) -> Categoria {
        match self {
            Tipo::Entrada => Categoria::Entrada,
            Tipo::Enviados => Categoria::Enviados,
            Tipo::Borradores => Categoria::Borradores,
            Tipo::Archivados => Categoria::Archivados,
            Tipo::Papelera => Categoria::Papelera,
            Tipo::Spam | Tipo::Otra => Categoria::Personalizadas,
        }
    }
    pub fn nombre(self) -> &'static str {
        match self {
            Tipo::Entrada => tr("Bandeja de entrada"),
            Tipo::Spam => tr("Spam"),
            t => t.categoria().nombre(),
        }
    }
    pub fn icono(self) -> &'static str {
        match self {
            Tipo::Entrada => "bandeja",
            Tipo::Enviados => "enviar",
            Tipo::Borradores => "nota",
            Tipo::Archivados => "archivar",
            Tipo::Papelera => "basura",
            Tipo::Spam => "alerta",
            Tipo::Otra => "carpeta",
        }
    }
}

/// Donde se cuenta lo que ocupa cada cosa. Cada byte cae en una sola categoria.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, PartialOrd, Ord, Hash)]
pub enum Categoria {
    Entrada,
    Enviados,
    Archivados,
    Papelera,
    Personalizadas,
    Adjuntos,
    Descargas,
    /// El diseño original (HTML) de los correos: se puede volver a pedir.
    Cache,
    Temporales,
    /// Solo se muestran: nunca se limpian.
    Borradores,
}

impl Categoria {
    /// Las que aceptan limites.
    pub const CON_LIMITE: [Categoria; 9] = [
        Categoria::Entrada,
        Categoria::Enviados,
        Categoria::Archivados,
        Categoria::Papelera,
        Categoria::Personalizadas,
        Categoria::Adjuntos,
        Categoria::Descargas,
        Categoria::Cache,
        Categoria::Temporales,
    ];

    pub fn nombre(self) -> &'static str {
        match self {
            Categoria::Entrada => tr("Bandeja de entrada"),
            Categoria::Enviados => tr("Enviados"),
            Categoria::Archivados => tr("Archivados"),
            Categoria::Papelera => tr("Papelera"),
            Categoria::Personalizadas => tr("Otras carpetas"),
            Categoria::Adjuntos => tr("Adjuntos"),
            Categoria::Descargas => tr("Descargas"),
            Categoria::Cache => tr("Caché de mensajes"),
            Categoria::Temporales => tr("Archivos temporales"),
            Categoria::Borradores => tr("Borradores"),
        }
    }
    pub fn icono(self) -> &'static str {
        match self {
            Categoria::Entrada => "bandeja",
            Categoria::Enviados => "enviar",
            Categoria::Archivados => "archivar",
            Categoria::Papelera => "basura",
            Categoria::Personalizadas => "carpeta",
            Categoria::Adjuntos => "clip",
            Categoria::Descargas => "bajada",
            Categoria::Cache => "base_datos",
            Categoria::Temporales => "reloj_arena",
            Categoria::Borradores => "nota",
        }
    }
    /// Sus elementos son mensajes (y no archivos).
    pub fn de_mensajes(self) -> bool {
        matches!(self, Categoria::Entrada | Categoria::Enviados | Categoria::Archivados | Categoria::Papelera | Categoria::Personalizadas)
    }
}

#[derive(Clone, Debug)]
pub struct Carpeta {
    pub id: i64,
    pub cuenta: i64,
    /// Como la llama el servidor.
    pub remoto: String,
    pub nombre: String,
    pub tipo: Tipo,
    pub uidvalidity: i64,
    /// El mensaje mas nuevo que ya se conoce.
    pub ultimo: i64,
    /// Huella de la carpeta la ultima vez (HIGHESTMODSEQ, UIDNEXT y total): si no cambio, no hay nada que hacer.
    pub huella: String,
    pub no_leidos: u32,
    pub total: u32,
}

/// Un mensaje recien llegado del proveedor, todavia sin guardar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nuevo {
    pub remoto: String,
    pub msgid: String,
    pub refs: String,
    /// Hilo segun el proveedor (X-GM-THRID, threadId de JMAP). Vacio: se arma con las referencias.
    pub hilo: String,
    pub de_nombre: String,
    pub de_dir: String,
    pub responder_a: String,
    pub para: String,
    pub cc: String,
    pub cco: String,
    pub asunto: String,
    pub fecha: i64,
    pub leido: bool,
    pub importante: bool,
    pub respondido: bool,
    pub mio: bool,
    pub tam: u64,
    pub etiquetas: Vec<String>,
    pub texto: Option<String>,
    /// Partes del correo que traen el texto y el HTML.
    pub cuerpo: Cuerpos,
    pub adjuntos: Vec<NuevoAdjunto>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Cuerpos {
    pub texto: Option<ParteTexto>,
    pub html: Option<ParteTexto>,
    /// Como darse de baja, segun el propio correo (List-Unsubscribe). Con «1 » adelante, basta un clic.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub baja: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParteTexto {
    pub parte: String,
    pub juego: String,
    pub codif: String,
    pub tam: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NuevoAdjunto {
    /// Numero de parte del correo (IMAP) o identificador del archivo (JMAP).
    pub parte: String,
    pub nombre: String,
    pub tipo: String,
    pub codif: String,
    pub tam: u64,
    /// Content-ID, si es una imagen que el propio correo muestra.
    pub cid: String,
}

/// Una fila de la lista: un mensaje, o una conversacion representada por su ultimo mensaje.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Resumen {
    pub id: i64,
    pub cuenta: i64,
    pub carpeta: i64,
    pub hilo: i64,
    /// Mensajes de la conversacion en esta vista.
    pub cuantos: u32,
    pub de: String,
    pub de_dir: String,
    pub para: String,
    pub asunto: String,
    pub vista: String,
    pub fecha: i64,
    pub leido: bool,
    pub importante: bool,
    pub fijado: bool,
    pub pendiente: bool,
    pub respondido: bool,
    pub mio: bool,
    pub adjuntos: u32,
    /// Cuando vuelve, si esta pospuesto.
    pub pospuesto: i64,
    pub etiquetas: Vec<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct Mensaje {
    pub id: i64,
    pub cuenta: i64,
    pub carpeta: i64,
    pub hilo: i64,
    pub remoto: String,
    pub msgid: String,
    pub refs: String,
    pub de_nombre: String,
    pub de_dir: String,
    pub responder_a: String,
    pub para: String,
    pub cc: String,
    pub cco: String,
    pub asunto: String,
    pub fecha: i64,
    pub leido: bool,
    pub importante: bool,
    pub fijado: bool,
    pub pendiente: bool,
    pub recordar: i64,
    pub mio: bool,
    pub tam: u64,
    /// None: no esta en este equipo, pero se puede pedir.
    pub texto: Option<String>,
    pub html: Option<String>,
    pub cuerpo: Cuerpos,
    pub adjuntos: Vec<Adjunto>,
    pub etiquetas: Vec<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct Adjunto {
    pub id: i64,
    pub mensaje: i64,
    pub parte: String,
    pub nombre: String,
    pub tipo: String,
    pub codif: String,
    pub cid: String,
    pub tam: u64,
    /// Nombre del archivo guardado dentro de Mail. None: no esta en este equipo.
    pub archivo: Option<String>,
    /// Lo guardo la persona (Descargas) y no la lectura (Adjuntos).
    pub descarga: bool,
    /// Por que no se bajo.
    pub motivo: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Etiqueta {
    pub id: i64,
    pub cuenta: i64,
    pub nombre: String,
    pub color: u8,
    /// Como se llama en el servidor. Vacio: solo existe en este equipo.
    pub remoto: String,
}

/// En que va un correo que se escribe aqui.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Salida {
    #[default]
    Borrador,
    /// Espera su hora.
    EnCola,
    /// Alguien (esta ventana o la tarea de Windows) lo esta enviando.
    Enviando,
    /// La conexion se corto justo al final: no se sabe si salio. Nunca se reenvia solo.
    Incierto,
}

impl Salida {
    pub fn de(n: i64) -> Salida {
        [Salida::Borrador, Salida::EnCola, Salida::Enviando, Salida::Incierto].get(n as usize).copied().unwrap_or_default()
    }
}

/// Un correo a medio escribir o esperando salir. Nunca se limpia.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Borrador {
    pub id: i64,
    pub cuenta: i64,
    pub para: String,
    pub cc: String,
    pub cco: String,
    pub asunto: String,
    pub cuerpo: Rico,
    /// El mensaje que se contesta o reenvia, tal cual (HTML ya limpio). No se edita: asi no se rompe.
    pub cita: String,
    /// De que mensaje sale la cita: de ahi se toman sus imagenes.
    pub cita_de: i64,
    pub firma: i64,
    /// Rutas de archivos de la persona («C:\…») o adjuntos de otro mensaje («adj:12|nombre|tamaño»).
    pub adjuntos: Vec<String>,
    pub responde_a: String,
    pub refs: String,
    pub error: String,
    pub fecha: i64,
    /// Message-ID con que saldra: se fija una vez, para poder comprobar si ya se envio.
    pub msgid: String,
    pub estado: Salida,
    pub enviar_en: i64,
    pub intentos: u32,
    /// Avisar si nadie contesta en estos dias (0 = no).
    pub seguir: u32,
    /// Copia en la carpeta de borradores del servidor.
    pub remoto: String,
    /// Cuando se subio esa copia.
    pub subido: i64,
}

impl Borrador {
    pub fn vacio(&self) -> bool {
        [&self.para, &self.cc, &self.cco, &self.asunto, &self.cuerpo.texto].iter().all(|t| t.trim().is_empty()) && self.adjuntos.is_empty()
    }
    /// Un envio normal que esta saliendo (o en los segundos para deshacerlo): no es algo programado. Si
    /// fallo y espera otro intento, si se muestra con los programados.
    pub fn saliendo(&self) -> bool {
        matches!(self.estado, Salida::EnCola | Salida::Enviando) && self.intentos == 0 && self.enviar_en - self.fecha <= 310
    }
    /// ¿Cambio algo que escribio la persona?
    pub fn igual(&self, o: &Borrador) -> bool {
        (self.cuenta, &self.para, &self.cc, &self.cco, &self.asunto, &self.cuerpo, &self.cita, self.firma, &self.adjuntos, self.seguir) == (o.cuenta, &o.para, &o.cc, &o.cco, &o.asunto, &o.cuerpo, &o.cita, o.firma, &o.adjuntos, o.seguir)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contacto {
    pub id: i64,
    pub nombre: String,
    pub correo: String,
    pub empresa: String,
    pub telefono: String,
    pub notas: String,
    pub favorito: bool,
    /// Lo creo, edito o importo la persona (y no salio solo del correo).
    pub propio: bool,
    /// Correos que se le han escrito.
    pub veces: u32,
    pub ultimo: i64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plantilla {
    pub id: i64,
    pub nombre: String,
    pub asunto: String,
    pub cuerpo: Rico,
    /// Respuesta rapida: se ofrece con un clic al contestar.
    pub rapida: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Firma {
    pub id: i64,
    pub nombre: String,
    /// 0 = sirve para cualquier cuenta.
    pub cuenta: i64,
    pub cuerpo: Rico,
    /// Logo o foto (PNG, JPEG o GIF) y a donde lleva.
    pub imagen: Vec<u8>,
    pub enlace: String,
}

/// Como se reparte la ventana.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize, Default)]
pub enum Disposicion {
    /// Lista y lectura lado a lado.
    #[default]
    Dividida,
    /// Solo la lista; al abrir un correo ocupa su lugar.
    Lista,
    /// Solo el correo, sin nada a los lados.
    Lectura,
}

/// Que avisos de Windows se muestran.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Avisos {
    pub activos: bool,
    /// Muestra quien escribe y el asunto. Apagado, el aviso solo dice que hay correo.
    pub previa: bool,
    pub solo_importantes: bool,
    pub solo_favoritos: bool,
    pub silencio: bool,
    /// Horas (0 a 23) en que no suena ni aparece nada.
    pub desde: u32,
    pub hasta: u32,
    /// Carpetas con el aviso cambiado a mano. Sin nada puesto avisa solo la de entrada.
    pub carpetas: BTreeMap<i64, bool>,
}

impl Default for Avisos {
    fn default() -> Self {
        Avisos { activos: true, previa: true, solo_importantes: false, solo_favoritos: false, silencio: false, desde: 22, hasta: 8, carpetas: BTreeMap::new() }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Ajustes {
    pub disposicion: Disposicion,
    /// Agrupa las respuestas en conversaciones.
    pub hilos: bool,
    pub avisos: Avisos,
    /// Segundos para arrepentirse de un envio.
    pub deshacer: u32,
    /// Revisa el correo aunque la ventana este cerrada, cada tantos minutos (0 = no).
    pub fondo: u32,
    /// Imagenes de internet: apagado, se piden por mensaje o por remitente.
    pub imagenes: bool,
    pub lateral: bool,
}

impl Default for Ajustes {
    fn default() -> Self {
        Ajustes { disposicion: Disposicion::Dividida, hilos: true, avisos: Avisos::default(), deshacer: 10, fondo: 0, imagenes: false, lateral: true }
    }
}

pub fn ahora() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub const DIA: i64 = 86_400;

/// Fecha local: (año, mes, dia, hora, minuto).
pub fn local(ts: i64) -> (i32, u32, u32, u32, u32) {
    let l = local_sys(ts);
    (l.wYear as i32, l.wMonth as u32, l.wDay as u32, l.wHour as u32, l.wMinute as u32)
}

fn local_sys(ts: i64) -> windows::Win32::Foundation::SYSTEMTIME {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let t = (ts.clamp(0, 250_000_000_000) as u64 + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    let (mut u, mut l) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        let _ = FileTimeToSystemTime(&ft, &mut u);
        let _ = SystemTimeToTzSpecificLocalTime(None, &u, &mut l);
    }
    l
}

/// De fecha local a segundos desde 1970. None si esa fecha no existe.
pub fn de_local(a: i32, mes: u32, dia: u32, hora: u32, min: u32) -> Option<i64> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{SystemTimeToFileTime, TzSpecificLocalTimeToSystemTime};
    let l = SYSTEMTIME { wYear: u16::try_from(a).ok()?, wMonth: mes as u16, wDay: dia as u16, wHour: hora as u16, wMinute: min as u16, ..Default::default() };
    let (mut u, mut f) = (SYSTEMTIME::default(), FILETIME::default());
    unsafe {
        TzSpecificLocalTimeToSystemTime(None, &l, &mut u).ok()?;
        SystemTimeToFileTime(&u, &mut f).ok()?;
    }
    Some((((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64) / 10_000_000) as i64 - 11_644_473_600)
}

/// Dia de la semana (0 = domingo).
pub fn dia_semana(ts: i64) -> u32 {
    local_sys(ts).wDayOfWeek as u32
}

/// «14:05» si es de hoy, «4 dic» si es de este año y si no la fecha completa.
pub fn cuando(ts: i64) -> String {
    let (h, f) = (local(ahora()), local(ts));
    if (h.0, h.1, h.2) == (f.0, f.1, f.2) {
        format!("{:02}:{:02}", f.3, f.4)
    } else if h.0 == f.0 {
        crate::i18n::fecha_corta(f.2, (f.1.max(1) - 1) as usize)
    } else {
        format!("{:02}-{:02}-{}", f.2, f.1, f.0)
    }
}

/// «dom 20 dic, 14:05», con el año si no es este.
pub fn cuando_largo(ts: i64) -> String {
    let f = local(ts);
    let anio = if f.0 == local(ahora()).0 { String::new() } else { format!(" {}", f.0) };
    format!("{} {}{anio}, {:02}:{:02}", crate::i18n::dia_corto(dia_semana(ts) as usize), crate::i18n::fecha_corta(f.2, (f.1.max(1) - 1) as usize), f.3, f.4)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn fechas_de_ida_y_vuelta() {
        let t = 1_800_000_000 / 60 * 60;
        let f = local(t);
        assert_eq!(de_local(f.0, f.1, f.2, f.3, f.4), Some(t));
        assert_eq!(de_local(2026, 2, 31, 0, 0), None);
        assert_eq!(dia_semana(de_local(2026, 12, 20, 12, 0).unwrap()), 0);
    }
}

//! Invitaciones de calendario (.ics) que llegan en un correo: que dicen y como se contestan. La
//! respuesta es un correo a quien invita, con un .ics que su calendario entiende (iTIP, RFC 5546).

use super::modelo::{ahora, local};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Invitacion {
    /// REQUEST (invita), CANCEL (se cancelo) o REPLY (alguien contesto).
    pub metodo: String,
    pub uid: String,
    pub secuencia: String,
    pub titulo: String,
    pub lugar: String,
    pub detalle: String,
    /// Segundos desde 1970 (UTC).
    pub ini: i64,
    pub fin: i64,
    pub todo_el_dia: bool,
    pub se_repite: bool,
    /// (nombre, correo)
    pub organiza: (String, String),
    /// (nombre, correo, ACCEPTED / DECLINED / TENTATIVE / …)
    pub invitados: Vec<(String, String, String)>,
    /// Enlace para entrar a la reunion.
    pub enlace: String,
    /// Las lineas originales de fecha, para contestar con las mismas.
    fechas: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Respuesta {
    Si,
    TalVez,
    No,
}

pub fn es_ics(nombre: &str, tipo: &str) -> bool {
    tipo.contains("calendar") || tipo.contains("application/ics") || nombre.to_lowercase().ends_with(".ics")
}

/// Une las lineas partidas: las que siguen empiezan con un espacio.
fn lineas(t: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for l in t.split('\n').map(|l| l.trim_end_matches('\r')) {
        match (l.strip_prefix([' ', '\t']), v.last_mut()) {
            (Some(r), Some(u)) => u.push_str(r),
            _ if !l.is_empty() => v.push(l.to_string()),
            _ => {}
        }
    }
    v
}

/// «NOMBRE;PARAM=x:valor». Los dos puntos dentro de comillas no cuentan.
fn partir(l: &str) -> Option<(String, Vec<(String, String)>, &str)> {
    let mut comillas = false;
    let i = l.char_indices().find(|(_, c)| {
        comillas ^= *c == '"';
        *c == ':' && !comillas
    })?;
    let mut p = l[..i.0].split(';');
    let n = p.next()?.to_uppercase();
    Some((n, p.filter_map(|x| x.split_once('=')).map(|(k, v)| (k.to_uppercase(), v.trim_matches('"').to_string())).collect(), &l[i.0 + 1..]))
}

fn sin_escapes(t: &str) -> String {
    let mut s = String::with_capacity(t.len());
    let mut c = t.chars();
    while let Some(x) = c.next() {
        s.push(match x {
            '\\' => match c.next() {
                Some('n' | 'N') => '\n',
                Some(y) => y,
                None => break,
            },
            x => x,
        });
    }
    s.trim().to_string()
}

/// Dias desde 1970 de una fecha.
fn dias(a: i64, m: i64, d: i64) -> i64 {
    let a = if m <= 2 { a - 1 } else { a };
    let era = a.div_euclid(400);
    let ya = a - era * 400;
    let yd = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + ya * 365 + ya / 4 - ya / 100 + yd - 719_468
}

/// «20261224T153000» como si fuera UTC. El segundo dato: si trae hora.
fn momento(t: &str) -> Option<(i64, bool)> {
    let n = |r: std::ops::Range<usize>| t.get(r).and_then(|x| x.parse::<i64>().ok());
    let d = dias(n(0..4)?, n(4..6).filter(|m| (1..=12).contains(m))?, n(6..8)?) * 86_400;
    match t.as_bytes().get(8) {
        Some(b'T') => Some((d + n(9..11)? * 3600 + n(11..13)? * 60 + n(13..15).unwrap_or(0), true)),
        _ => Some((d, false)),
    }
}

/// «-0300» en segundos.
fn desfase(t: &str) -> i64 {
    let (s, r) = t.strip_prefix('-').map(|r| (-1, r)).unwrap_or((1, t.trim_start_matches('+')));
    let n = |a: usize| r.get(a..a + 2).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    s * (n(0) * 3600 + n(2) * 60)
}

/// Una regla de huso horario: desde que mes, semana y dia rige, y a cuanto de UTC deja el reloj.
#[derive(Default, Clone, Debug)]
struct Regla {
    zona: String,
    desfase: i64,
    /// (mes, cual del mes (-1 = el ultimo), dia de la semana, segundos del dia)
    desde: Option<(i64, i64, i64, i64)>,
}

fn dia_de_regla(a: i64, r: (i64, i64, i64, i64)) -> i64 {
    let (m, k, w, s) = r;
    let semana = |d: i64| (d + 4).rem_euclid(7);
    let d = if k > 0 {
        let p = dias(a, m, 1);
        p + (w - semana(p)).rem_euclid(7) + (k - 1) * 7
    } else {
        let u = if m == 12 { dias(a + 1, 1, 1) } else { dias(a, m + 1, 1) } - 1;
        u - (semana(u) - w).rem_euclid(7) + (k + 1) * 7
    };
    d * 86_400 + s
}

/// El desfase que rige en esa zona en el momento local `t`.
fn en_zona(reglas: &[Regla], zona: &str, t: i64) -> Option<i64> {
    let v: Vec<&Regla> = reglas.iter().filter(|r| r.zona == zona).collect();
    let (a, _, _, _, _) = local(t);
    // La ultima regla que empezo antes de ese momento, este año o el anterior.
    let mejor = [a as i64 - 1, a as i64].into_iter().flat_map(|a| v.iter().filter_map(move |r| r.desde.map(|d| (dia_de_regla(a, d), r.desfase)))).filter(|x| x.0 <= t).max_by_key(|x| x.0).map(|x| x.1);
    mejor.or(v.first().map(|r| r.desfase))
}

/// El reloj de este equipo, si la zona no viene explicada.
fn local_a_utc(t: i64) -> i64 {
    let d = t.div_euclid(86_400);
    // De dias a fecha, probando desde una estimacion.
    let a = (1970 + d / 366..).find(|a| dias(a + 1, 1, 1) > d).unwrap_or(1970);
    let m = (1..=12).rev().find(|m| dias(a, *m, 1) <= d).unwrap_or(1);
    let s = t.rem_euclid(86_400);
    super::modelo::de_local(a as i32, m as u32, (d - dias(a, m, 1) + 1) as u32, (s / 3600) as u32, (s % 3600 / 60) as u32).unwrap_or(t)
}

pub fn leer(t: &str) -> Option<Invitacion> {
    let l = lineas(t);
    let mut i = Invitacion::default();
    let mut dentro: Vec<String> = Vec::new();
    let mut reglas: Vec<Regla> = Vec::new();
    let mut zona = String::new();
    let mut fechas: Vec<(bool, i64, bool, String, bool)> = Vec::new();
    let mut dura = 0;
    let mut eventos = 0;
    for x in &l {
        let Some((n, p, v)) = partir(x) else { continue };
        let par = |k: &str| p.iter().find(|q| q.0 == k).map(|q| q.1.clone()).unwrap_or_default();
        match n.as_str() {
            "BEGIN" => {
                dentro.push(v.to_uppercase());
                match v.to_uppercase().as_str() {
                    "VEVENT" => eventos += 1,
                    "STANDARD" | "DAYLIGHT" => reglas.push(Regla { zona: zona.clone(), ..Default::default() }),
                    _ => {}
                }
                continue;
            }
            "END" => {
                dentro.pop();
                continue;
            }
            "METHOD" => {
                i.metodo = v.trim().to_uppercase();
                continue;
            }
            _ => {}
        }
        match (dentro.last().map(String::as_str), n.as_str()) {
            (Some("VTIMEZONE"), "TZID") => zona = v.trim().to_string(),
            (Some("STANDARD" | "DAYLIGHT"), k) => {
                let Some(r) = reglas.last_mut() else { continue };
                match k {
                    "TZOFFSETTO" => r.desfase = desfase(v.trim()),
                    "DTSTART" => {
                        if let (Some((s, _)), Some(d)) = (momento(v), r.desde.as_mut()) {
                            d.3 = s.rem_euclid(86_400);
                        } else if let Some((s, _)) = momento(v) {
                            r.desde = Some((0, 0, 0, s.rem_euclid(86_400)));
                        }
                    }
                    "RRULE" => {
                        let g = |k: &str| v.split(';').filter_map(|x| x.split_once('=')).find(|x| x.0 == k).map(|x| x.1);
                        let dia = g("BYDAY").unwrap_or("");
                        let (c, d) = dia.split_at(dia.len().saturating_sub(2));
                        let w = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"].iter().position(|x| *x == d);
                        if let (Some(m), Some(w)) = (g("BYMONTH").and_then(|m| m.parse().ok()), w) {
                            r.desde = Some((m, c.parse().unwrap_or(1), w as i64, r.desde.map_or(0, |d| d.3)));
                        }
                    }
                    _ => {}
                }
            }
            // Solo el primero: los demas son cambios a una de las repeticiones.
            (Some("VEVENT"), k) if eventos == 1 => match k {
                "UID" => i.uid = v.trim().into(),
                "SEQUENCE" => i.secuencia = v.trim().into(),
                "SUMMARY" => i.titulo = super::mime::una_linea(&sin_escapes(v)),
                "LOCATION" => i.lugar = super::mime::una_linea(&sin_escapes(v)),
                "DESCRIPTION" => i.detalle = sin_escapes(v).chars().take(4000).collect(),
                "RRULE" => i.se_repite = true,
                "STATUS" if v.trim() == "CANCELLED" => i.metodo = "CANCEL".into(),
                "URL" | "X-GOOGLE-CONFERENCE" | "X-MICROSOFT-SKYPETEAMSMEETINGURL" if v.starts_with("https://") && (i.enlace.is_empty() || k != "URL") => i.enlace = v.trim().into(),
                "ORGANIZER" => i.organiza = (super::mime::una_linea(&par("CN")), correo(v)),
                "ATTENDEE" => i.invitados.push((super::mime::una_linea(&par("CN")), correo(v), par("PARTSTAT").to_uppercase())),
                "DTSTART" | "DTEND" => {
                    if let Some((t, hora)) = momento(v) {
                        fechas.push((k == "DTSTART", t, hora, if v.trim_end().ends_with('Z') { "Z".into() } else { par("TZID") }, v.trim_end().ends_with('Z')));
                        i.fechas.push(x.clone());
                    }
                }
                "DURATION" => dura = duracion(v),
                "RECURRENCE-ID" => i.fechas.push(x.clone()),
                _ => {}
            },
            _ => {}
        }
    }
    reglas.retain_mut(|r| {
        // Sin mes, rige siempre.
        r.desde = r.desde.filter(|d| d.0 > 0);
        !r.zona.is_empty()
    });
    let a_utc = |f: &(bool, i64, bool, String, bool)| match f {
        (_, t, false, ..) => local_a_utc(*t),
        (_, t, _, _, true) => *t,
        (_, t, _, z, _) => en_zona(&reglas, z, *t).map_or_else(|| local_a_utc(*t), |d| t - d),
    };
    let ini = fechas.iter().find(|f| f.0)?;
    i.ini = a_utc(ini);
    i.todo_el_dia = !ini.2;
    i.fin = fechas.iter().find(|f| !f.0).map(a_utc).filter(|f| *f > i.ini).unwrap_or(i.ini + if dura > 0 { dura } else if i.todo_el_dia { 86_400 } else { 0 });
    if i.enlace.is_empty() {
        const SALAS: [&str; 6] = ["meet.google.com/", "zoom.us/", "teams.microsoft.com/", "teams.live.com/", "webex.com/", "whereby.com/"];
        i.enlace = format!("{} {}", i.lugar, i.detalle).split(|c: char| c.is_whitespace() || "<>\"()".contains(c)).find(|u| u.starts_with("https://") && SALAS.iter().any(|s| u.contains(s))).unwrap_or("").to_string();
    }
    (!i.titulo.is_empty() || !i.uid.is_empty()).then_some(i)
}

fn correo(v: &str) -> String {
    let v = v.trim();
    v.get(..7).filter(|p| p.eq_ignore_ascii_case("mailto:")).map_or(v, |_| &v[7..]).chars().filter(|c| !c.is_whitespace() && !c.is_control()).collect()
}

/// «PT1H30M», «P1D».
fn duracion(v: &str) -> i64 {
    let (mut s, mut n) = (0, 0);
    for c in v.chars() {
        match c {
            '0'..='9' => n = n * 10 + c as i64 - '0' as i64,
            c => {
                s += n * match c {
                    'W' => 604_800,
                    'D' => 86_400,
                    'H' => 3600,
                    'M' => 60,
                    'S' => 1,
                    _ => 0,
                };
                n = 0;
            }
        }
    }
    s
}

fn escapar(t: &str) -> String {
    t.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n")
}

/// El .ics con la respuesta. `yo`: la direccion con que me invitaron.
pub fn contestar(i: &Invitacion, yo: &str, nombre: &str, r: Respuesta) -> String {
    let f = {
        let t = ahora();
        let d = t.div_euclid(86_400);
        let a = (1970 + d / 366..).find(|a| dias(a + 1, 1, 1) > d).unwrap_or(1970);
        let m = (1..=12).rev().find(|m| dias(a, *m, 1) <= d).unwrap_or(1);
        let s = t.rem_euclid(86_400);
        format!("{a:04}{m:02}{:02}T{:02}{:02}{:02}Z", d - dias(a, m, 1) + 1, s / 3600, s % 3600 / 60, s % 60)
    };
    let e = match r {
        Respuesta::Si => "ACCEPTED",
        Respuesta::TalVez => "TENTATIVE",
        Respuesta::No => "DECLINED",
    };
    let cn = |n: &str| if n.is_empty() { String::new() } else { format!(";CN=\"{}\"", n.replace(['"', '\r', '\n'], "")) };
    let mut v = vec!["BEGIN:VCALENDAR".to_string(), "PRODID:-//Vantel//Mail//ES".into(), "VERSION:2.0".into(), "METHOD:REPLY".into(), "BEGIN:VEVENT".into(), format!("UID:{}", i.uid), format!("SEQUENCE:{}", if i.secuencia.is_empty() { "0" } else { &i.secuencia }), format!("DTSTAMP:{f}")];
    v.extend(i.fechas.iter().cloned());
    v.push(format!("SUMMARY:{}", escapar(&i.titulo)));
    v.push(format!("ORGANIZER{}:mailto:{}", cn(&i.organiza.0), i.organiza.1));
    v.push(format!("ATTENDEE;PARTSTAT={e}{}:mailto:{yo}", cn(nombre)));
    v.extend(["END:VEVENT".to_string(), "END:VCALENDAR".into()]);
    // Ninguna linea de mas de 75 bytes.
    let mut s = String::new();
    for l in v {
        let mut n = 0;
        for c in l.chars() {
            if n + c.len_utf8() > 73 {
                s.push_str("\r\n ");
                n = 1;
            }
            s.push(c);
            n += c.len_utf8();
        }
        s.push_str("\r\n");
    }
    s
}

#[cfg(test)]
mod pruebas {
    use super::*;

    const ZONA: &str = "BEGIN:VTIMEZONE\r\nTZID:Chile\r\nBEGIN:STANDARD\r\nDTSTART:19700405T000000\r\nRRULE:FREQ=YEARLY;BYMONTH=4;BYDAY=1SU\r\nTZOFFSETFROM:-0300\r\nTZOFFSETTO:-0400\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:19700906T000000\r\nRRULE:FREQ=YEARLY;BYMONTH=9;BYDAY=1SU\r\nTZOFFSETFROM:-0400\r\nTZOFFSETTO:-0300\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n";

    fn ics(fechas: &str) -> String {
        format!("BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\n{ZONA}BEGIN:VEVENT\r\nUID:abc@x\r\nSEQUENCE:2\r\n{fechas}SUMMARY:Reunión\\, primera\r\n  parte\r\nLOCATION:Sala 3\r\nDESCRIPTION:Hola\\nÚnete: https://meet.google.com/abc-defg-hij\r\nORGANIZER;CN=\"Soto: Ana\":mailto:ana@x.cl\r\nATTENDEE;PARTSTAT=NEEDS-ACTION;CN=Beto:MAILTO:beto@x.cl\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n")
    }

    #[test]
    fn lee_la_invitacion() {
        let i = leer(&ics("DTSTART;TZID=Chile:20261224T153000\r\nDTEND;TZID=Chile:20261224T163000\r\n")).unwrap();
        // Diciembre: horario de verano, tres horas menos que UTC.
        assert_eq!((i.ini, i.fin - i.ini), (dias(2026, 12, 24) * 86_400 + 18 * 3600 + 1800, 3600));
        assert_eq!((i.metodo.as_str(), i.titulo.as_str(), i.lugar.as_str(), i.enlace.as_str()), ("REQUEST", "Reunión, primera parte", "Sala 3", "https://meet.google.com/abc-defg-hij"));
        assert_eq!(i.organiza, ("Soto: Ana".into(), "ana@x.cl".into()));
        assert_eq!(i.invitados[0].1, "beto@x.cl");
        // Julio: cuatro horas.
        let j = leer(&ics("DTSTART;TZID=Chile:20260715T100000\r\nDURATION:PT1H30M\r\n")).unwrap();
        assert_eq!((j.ini, j.fin - j.ini), (dias(2026, 7, 15) * 86_400 + 14 * 3600, 5400));
        let u = leer(&ics("DTSTART:20260101T120000Z\r\n")).unwrap();
        assert_eq!(u.ini, dias(2026, 1, 1) * 86_400 + 43_200);
        let d = leer(&ics("DTSTART;VALUE=DATE:20260918\r\n")).unwrap();
        assert!(d.todo_el_dia && local(d.ini) == (2026, 9, 18, 0, 0) && d.fin - d.ini == 86_400);
        assert_eq!(leer("BEGIN:VCALENDAR\r\nEND:VCALENDAR"), None);
        assert_eq!(leer("cualquier cosa"), None);
        assert_eq!((dias(1970, 1, 1), dias(2000, 3, 1)), (0, 11_017));
    }

    #[test]
    fn contesta_con_las_mismas_fechas() {
        let i = leer(&ics("DTSTART;TZID=Chile:20261224T153000\r\n")).unwrap();
        let r = contestar(&i, "beto@x.cl", "Beto \"B\" Ríos", Respuesta::TalVez);
        assert!(r.lines().all(|l| l.len() <= 75), "{r}");
        let l = lineas(&r);
        for x in ["METHOD:REPLY", "UID:abc@x", "SEQUENCE:2", "DTSTART;TZID=Chile:20261224T153000", "SUMMARY:Reunión\\, primera parte", "ATTENDEE;PARTSTAT=TENTATIVE;CN=\"Beto B Ríos\":mailto:beto@x.cl", "ORGANIZER;CN=\"Soto: Ana\":mailto:ana@x.cl"] {
            assert!(l.iter().any(|y| y == x), "falta {x} en {r}");
        }
        assert!(es_ics("invite.ics", "application/octet-stream") && es_ics("x", "text/calendar") && !es_ics("a.pdf", "application/pdf"));
    }
}

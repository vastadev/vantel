//! Historial y cookies por fecha. Los navegadores los guardan en SQLite: borrar el archivo entero
//! perderia todo, asi que se sacan solo las filas del rango. El navegador tiene que estar cerrado.

use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use super::limpieza::{Navegador, Rango};

/// Chromium cuenta microsegundos desde 1601; Firefox, desde 1970.
fn micros(m: Navegador, r: Rango) -> (i64, i64) {
    let base = if m == Navegador::Chromium { 11_644_473_600 } else { 0 };
    let f = |s: i64| (s + base).saturating_mul(1_000_000);
    (r.desde.map_or(i64::MIN, f), r.hasta.map_or(i64::MAX, |h| f(h).saturating_add(999_999)))
}

fn abrir(p: &Path, escribir: bool) -> Option<Connection> {
    if !p.is_file() {
        return None;
    }
    let c = Connection::open_with_flags(p, if escribir { OpenFlags::SQLITE_OPEN_READ_WRITE } else { OpenFlags::SQLITE_OPEN_READ_ONLY } | OpenFlags::SQLITE_OPEN_NO_MUTEX).ok()?;
    let _ = c.busy_timeout(std::time::Duration::from_millis(500));
    Some(c)
}

fn hay(c: &Connection, tabla: &str) -> bool {
    c.query_row("SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1", [tabla], |_| Ok(())).is_ok()
}

/// Cuenta las filas del rango; con `borrar`, ademas las quita con todo lo que cuelga de ellas.
fn filas(p: &Path, tabla: &str, col: &str, (a, b): (i64, i64), borrar: Option<&[(&str, &str)]>) -> u64 {
    let Some(mut c) = abrir(p, borrar.is_some()) else { return 0 };
    if !hay(&c, tabla) {
        return 0;
    }
    let n = c.query_row(&format!("SELECT count(*) FROM {tabla} WHERE {col} BETWEEN ?1 AND ?2"), [a, b], |r| r.get::<_, i64>(0)).unwrap_or(0).max(0) as u64;
    let Some(despues) = borrar.filter(|_| n > 0) else { return n };
    let r = (|| -> rusqlite::Result<()> {
        let t = c.transaction()?;
        t.execute(&format!("DELETE FROM {tabla} WHERE {col} BETWEEN ?1 AND ?2"), [a, b])?;
        for (tabla, sql) in despues {
            if hay(&t, tabla) {
                t.execute(sql, [])?;
            }
        }
        t.commit()
    })();
    match r {
        Ok(()) => {
            // Lo borrado no queda legible dentro del archivo.
            let _ = c.execute_batch("VACUUM");
            n
        }
        Err(e) => {
            crate::config::log(&format!("Cleaner, {}: {e}", p.display()));
            0
        }
    }
}

pub fn historial(m: Navegador, perfil: &Path, r: Rango, borrar: bool) -> u64 {
    match m {
        Navegador::Chromium => filas(
            &perfil.join("History"),
            "visits",
            "visit_time",
            micros(m, r),
            borrar.then_some(&[
                ("urls", "DELETE FROM urls WHERE id NOT IN (SELECT url FROM visits)"),
                ("urls", "UPDATE urls SET last_visit_time = (SELECT max(visit_time) FROM visits WHERE visits.url = urls.id), visit_count = (SELECT count(*) FROM visits WHERE visits.url = urls.id)"),
                ("keyword_search_terms", "DELETE FROM keyword_search_terms WHERE url_id NOT IN (SELECT id FROM urls)"),
                ("visit_source", "DELETE FROM visit_source WHERE id NOT IN (SELECT id FROM visits)"),
                ("content_annotations", "DELETE FROM content_annotations WHERE visit_id NOT IN (SELECT id FROM visits)"),
                ("context_annotations", "DELETE FROM context_annotations WHERE visit_id NOT IN (SELECT id FROM visits)"),
                ("clusters_and_visits", "DELETE FROM clusters_and_visits WHERE visit_id NOT IN (SELECT id FROM visits)"),
            ]),
        ),
        // Lo que es favorito tiene `foreign_count` mayor que cero: se queda.
        Navegador::Firefox => filas(
            &perfil.join("places.sqlite"),
            "moz_historyvisits",
            "visit_date",
            micros(m, r),
            borrar.then_some(&[
                ("moz_places", "DELETE FROM moz_places WHERE foreign_count = 0 AND url NOT LIKE 'place:%' AND id NOT IN (SELECT place_id FROM moz_historyvisits)"),
                ("moz_inputhistory", "DELETE FROM moz_inputhistory WHERE place_id NOT IN (SELECT id FROM moz_places)"),
            ]),
        ),
    }
}

fn galletas(m: Navegador, perfil: &Path) -> PathBuf {
    match m {
        Navegador::Firefox => perfil.join("cookies.sqlite"),
        Navegador::Chromium => {
            let n = perfil.join("Network\\Cookies");
            if n.exists() { n } else { perfil.join("Cookies") }
        }
    }
}

pub fn cookies(m: Navegador, perfil: &Path, r: Rango, borrar: bool) -> u64 {
    let (tabla, col) = if m == Navegador::Chromium { ("cookies", "last_access_utc") } else { ("moz_cookies", "lastAccessed") };
    filas(&galletas(m, perfil), tabla, col, micros(m, r), borrar.then_some(&[]))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn historial_por_fecha() {
        let d = std::env::temp_dir().join(format!("vantel-historial-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("Network")).unwrap();
        let t = |s: i64| (s + 11_644_473_600) * 1_000_000;
        let c = Connection::open(d.join("History")).unwrap();
        c.execute_batch("CREATE TABLE urls(id INTEGER PRIMARY KEY, url TEXT, visit_count INTEGER, last_visit_time INTEGER); CREATE TABLE visits(id INTEGER PRIMARY KEY, url INTEGER, visit_time INTEGER); CREATE TABLE keyword_search_terms(url_id INTEGER, term TEXT);").unwrap();
        for (u, w) in [(1, 100), (1, 5000), (2, 200)] {
            c.execute("INSERT OR IGNORE INTO urls VALUES(?1, 'https://x.cl/' || ?1, 9, ?2)", [u, t(9999)]).unwrap();
            c.execute("INSERT INTO visits(url, visit_time) VALUES(?1, ?2)", [u, t(w)]).unwrap();
        }
        c.execute("INSERT INTO keyword_search_terms VALUES(2, 'regalo')", []).unwrap();
        drop(c);
        let r = Rango { desde: None, hasta: Some(1000) };
        assert_eq!(historial(Navegador::Chromium, &d, r, false), 2);
        assert_eq!(historial(Navegador::Chromium, &d, r, true), 2);
        assert_eq!(historial(Navegador::Chromium, &d, Rango::default(), false), 1);
        let c = Connection::open(d.join("History")).unwrap();
        // Queda la pagina que se visito despues, con su cuenta corregida; la otra y su busqueda, no.
        assert_eq!(c.query_row("SELECT group_concat(id || ':' || visit_count || ':' || last_visit_time) FROM urls", [], |r| r.get::<_, String>(0)).unwrap(), format!("1:1:{}", t(5000)));
        assert_eq!(c.query_row("SELECT count(*) FROM keyword_search_terms", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        drop(c);
        let c = Connection::open(d.join("Network\\Cookies")).unwrap();
        c.execute_batch(&format!("CREATE TABLE cookies(name TEXT, last_access_utc INTEGER); INSERT INTO cookies VALUES('a',{}),('b',{});", t(10), t(5000))).unwrap();
        drop(c);
        assert_eq!((cookies(Navegador::Chromium, &d, r, true), cookies(Navegador::Chromium, &d, Rango::default(), false)), (1, 1));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn firefox_conserva_favoritos() {
        let d = std::env::temp_dir().join(format!("vantel-places-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let c = Connection::open(d.join("places.sqlite")).unwrap();
        c.execute_batch("CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url TEXT, foreign_count INTEGER); CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, place_id INTEGER, visit_date INTEGER); INSERT INTO moz_places VALUES(1,'https://a.cl',0),(2,'https://favorito.cl',1); INSERT INTO moz_historyvisits(place_id, visit_date) VALUES(1,5000000),(2,6000000);").unwrap();
        drop(c);
        assert_eq!(historial(Navegador::Firefox, &d, Rango::default(), true), 2);
        let c = Connection::open(d.join("places.sqlite")).unwrap();
        assert_eq!(c.query_row("SELECT group_concat(url) FROM moz_places", [], |r| r.get::<_, String>(0)).unwrap(), "https://favorito.cl");
        drop(c);
        let _ = std::fs::remove_dir_all(&d);
    }
}

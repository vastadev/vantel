//! Recorrer un comprimido como si fuera una carpeta.
//!
//! La ruta es la del comprimido mas lo de adentro («D:\fotos.zip\playa\1.jpg»), asi entra al
//! historial, a las pestanas y a la barra de direccion sin nada especial. Solo se mira y se saca:
//! para abrir, copiar o arrastrar algo se extrae antes a una carpeta temporal.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use super::datos::Item;
use super::empaque::{self, Fallo};
use crate::i18n::tr;

/// Si se puede entrar a este comprimido. Los .iso los monta Windows al abrirlos.
fn se_entra(p: &Path) -> bool {
    empaque::se_lista(p) && p.is_file()
}

/// Separa el comprimido de lo de adentro (con «/»). `None` si la ruta no pasa por ninguno.
pub fn partir(p: &Path) -> Option<(PathBuf, String)> {
    // Casi siempre no hay ninguno: se mira el texto antes de ir al disco.
    let t = p.to_string_lossy().to_lowercase();
    if !empaque::LISTADAS.iter().any(|e| t.contains(e)) {
        return None;
    }
    for a in p.ancestors() {
        if empaque::se_lista(a) && a.is_file() {
            let d = p.strip_prefix(a).ok()?.to_string_lossy().replace('\\', "/");
            return Some((a.to_path_buf(), d));
        }
        if a.exists() {
            return None;
        }
    }
    None
}

/// La carpeta que se ve es el interior de un comprimido.
pub fn mirando(dir: &Path) -> bool {
    partir(dir).is_some()
}

/// Algo que esta dentro de un comprimido (el comprimido mismo no cuenta).
pub fn adentro(p: &Path) -> bool {
    partir(p).is_some_and(|x| !x.1.is_empty())
}

/// Al abrirlo se entra: un comprimido o una carpeta de adentro.
pub fn es_carpeta(p: &Path) -> bool {
    match partir(p) {
        Some((a, d)) if d.is_empty() => se_entra(&a),
        Some((a, d)) => {
            let pre = format!("{d}/");
            indice(&a).is_ok_and(|v| v.iter().any(|e| e.nombre.starts_with(&pre) || (e.nombre == d && e.tam.is_none())))
        }
        None => false,
    }
}

pub struct Entrada {
    /// Con «/» y sin barras en los extremos.
    pub nombre: String,
    /// `None` si es carpeta.
    pub tam: Option<u64>,
    pub fecha: Option<SystemTime>,
}

pub fn normal(n: &str) -> String {
    let n = n.replace('\\', "/");
    n.split('/').filter(|p| !p.is_empty() && *p != ".").collect::<Vec<_>>().join("/")
}

/// Lo que trae el comprimido. Se recuerda el ultimo, mientras no cambie.
fn indice(p: &Path) -> Result<Arc<Vec<Entrada>>, Fallo> {
    type Visto = (PathBuf, SystemTime, u64, Arc<Vec<Entrada>>);
    static U: Mutex<Option<Visto>> = Mutex::new(None);
    let m = std::fs::metadata(p)?;
    let (f, t) = (m.modified()?, m.len());
    if let Some(u) = U.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        if u.0 == p && u.1 == f && u.2 == t {
            return Ok(u.3.clone());
        }
    }
    let v: Vec<Entrada> = empaque::listar(p)?.into_iter().map(|(n, tam, fecha)| Entrada { nombre: normal(&n), tam, fecha }).filter(|e| !e.nombre.is_empty() && !e.nombre.split('/').any(|p| p == ".." || p.contains(':'))).collect();
    let v = Arc::new(v);
    *U.lock().unwrap_or_else(|e| e.into_inner()) = Some((p.to_path_buf(), f, t, v.clone()));
    Ok(v)
}

pub fn explicar(e: &Fallo) -> String {
    match e {
        Fallo::Clave => tr("Tiene contraseña: usa «Extraer aquí» en su menú y escríbela.").into(),
        Fallo::Otro(_) => tr("No se pudo leer este comprimido. Puede estar dañado o protegido.").into(),
    }
}

/// Los elementos de una carpeta de adentro.
pub fn leer(dir: &Path) -> Result<Vec<Item>, String> {
    let (a, d) = partir(dir).ok_or_else(|| tr("La carpeta ya no existe.").to_string())?;
    let v = indice(&a).map_err(|e| explicar(&e))?;
    let pre = if d.is_empty() { String::new() } else { format!("{d}/") };
    let mut hijos: BTreeMap<&str, Item> = BTreeMap::new();
    for e in v.iter() {
        let Some(r) = e.nombre.strip_prefix(&pre).filter(|r| !r.is_empty()) else { continue };
        // Muchos comprimidos no anotan las carpetas: se deducen de los archivos.
        let (n, mas) = r.split_once('/').map(|(n, _)| (n, true)).unwrap_or((r, false));
        let carpeta = mas || e.tam.is_none();
        let i = hijos.entry(n).or_insert_with(|| Item {
            nombre: n.into(),
            ruta: dir.join(n),
            dir: carpeta,
            tam: 0,
            fecha: None,
            oculto: false,
            sistema: false,
            ext: if carpeta { String::new() } else { Path::new(n).extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default() },
        });
        if !mas {
            i.tam = e.tam.unwrap_or(0);
            i.fecha = e.fecha;
        }
    }
    if hijos.is_empty() && !d.is_empty() && !es_carpeta(dir) {
        return Err(tr("La carpeta ya no existe.").into());
    }
    Ok(hijos.into_values().collect())
}

fn temporal() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let raiz = std::env::temp_dir().join("Vantel-comprimidos");
    if N.load(Relaxed) == 0 {
        // Lo de dias anteriores ya no lo usa nadie.
        for e in std::fs::read_dir(&raiz).into_iter().flatten().flatten() {
            if e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|t| t > Duration::from_secs(2 * 86_400))) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    raiz.join(format!("{}-{}", std::process::id(), N.fetch_add(1, Relaxed)))
}

/// Cuanto pesa lo elegido.
pub fn peso(rutas: &[PathBuf]) -> u64 {
    let Some((a, _)) = rutas.first().and_then(|r| partir(r)) else { return 0 };
    let Ok(v) = indice(&a) else { return 0 };
    let d: Vec<String> = rutas.iter().filter_map(|r| partir(r)).map(|x| x.1).collect();
    v.iter().filter(|e| d.iter().any(|d| bajo(&e.nombre, d))).filter_map(|e| e.tam).sum()
}

fn bajo(n: &str, d: &str) -> bool {
    n == d || n.strip_prefix(d).is_some_and(|r| r.starts_with('/'))
}

/// Extrae lo elegido a una carpeta temporal y devuelve donde quedo cada cosa. Lo que no esta en un
/// comprimido se devuelve igual.
pub fn sacar(rutas: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let partes: Vec<Option<(PathBuf, String)>> = rutas.iter().map(|r| partir(r).filter(|x| !x.1.is_empty())).collect();
    let Some(a) = partes.iter().flatten().next().map(|x| x.0.clone()) else { return Ok(rutas.to_vec()) };
    let quiero: Vec<String> = partes.iter().flatten().filter(|x| x.0 == a).map(|x| x.1.clone()).collect();
    let destino = temporal();
    std::fs::create_dir_all(&destino).map_err(|e| e.to_string())?;
    let nombre = |n: &str| -> Option<String> {
        let n = normal(n);
        let d = quiero.iter().find(|d| bajo(&n, d))?;
        // Se conserva lo de adentro, pero lo elegido queda arriba de todo.
        Some(n[d.rfind('/').map(|i| i + 1).unwrap_or(0)..].to_string())
    };
    empaque::extraer_algunos(&a, &destino, &quiero, &nombre).map_err(|e| {
        let _ = std::fs::remove_dir_all(&destino);
        explicar(&e)
    })?;
    heredar_marca(&a, &destino, 0);
    let mut v = Vec::new();
    for (r, p) in rutas.iter().zip(&partes) {
        match p {
            None => v.push(r.clone()),
            Some((_, d)) => {
                let q = destino.join(d.rsplit('/').next().unwrap_or(d));
                if !q.exists() {
                    return Err(tr("No se pudo sacar del comprimido.").into());
                }
                v.push(q);
            }
        }
    }
    Ok(v)
}

/// Un ZIP se puede cambiar sin volver a comprimirlo entero; los demas formatos, no.
pub fn se_edita(p: &Path) -> bool {
    partir(p).is_some_and(|(a, _)| a.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip") || e.eq_ignore_ascii_case("cbz")))
}

/// Reescribe el ZIP `a` en un archivo al lado y al final cambia uno por otro: si algo falla a medio
/// camino, el original queda como estaba. `quitar` dice que nombres se van; `poner`, (archivo, nombre).
fn reescribir(a: &Path, quitar: &dyn Fn(&str) -> bool, poner: &[(PathBuf, String)]) -> Result<(), String> {
    let mal = |e: zip::result::ZipError| e.to_string();
    let io = |e: std::io::Error| super::datos::error_claro(&e);
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(std::fs::File::open(a).map_err(io)?)).map_err(mal)?;
    let nuevo = a.with_file_name(format!(".vantel-{}-{}", std::process::id(), a.file_name().unwrap_or_default().to_string_lossy()));
    let r = (|| {
        let mut w = zip::ZipWriter::new(std::io::BufWriter::new(std::fs::File::create(&nuevo).map_err(io)?));
        w.set_raw_comment(z.comment().to_vec().into_boxed_slice());
        for i in 0..z.len() {
            let f = z.by_index_raw(i).map_err(mal)?;
            if f.encrypted() {
                return Err(tr("Este ZIP tiene contraseña: extráelo para cambiarlo.").to_string());
            }
            let n = normal(f.name());
            if !quitar(&n) && !poner.iter().any(|p| p.1.eq_ignore_ascii_case(&n)) {
                // Tal cual, sin descomprimir.
                w.raw_copy_file(f).map_err(mal)?;
            }
        }
        for (p, n) in poner {
            let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(std::fs::metadata(p).is_ok_and(|m| m.len() > u32::MAX as u64));
            if p.is_dir() {
                w.add_directory(format!("{n}/"), o).map_err(mal)?;
                continue;
            }
            w.start_file(n.as_str(), o).map_err(mal)?;
            std::io::copy(&mut std::fs::File::open(p).map_err(io)?, &mut w).map_err(io)?;
        }
        w.finish().map_err(mal)?.into_inner().map_err(|e| e.to_string())?.sync_all().map_err(io)
    })();
    drop(z);
    r.and_then(|_| std::fs::rename(&nuevo, a).map_err(io)).inspect_err(|_| {
        let _ = std::fs::remove_file(&nuevo);
    })
}

/// Mete archivos y carpetas en la carpeta `dir` de un ZIP. Lo que ya estaba con ese nombre se reemplaza.
pub fn meter(dir: &Path, rutas: &[PathBuf]) -> Result<usize, String> {
    let (a, d) = partir(dir).ok_or_else(|| tr("La carpeta ya no existe.").to_string())?;
    fn juntar(p: &Path, n: String, v: &mut Vec<(PathBuf, String)>) {
        if p.is_dir() {
            v.push((p.to_path_buf(), n.clone()));
            for e in std::fs::read_dir(p).into_iter().flatten().flatten() {
                juntar(&e.path(), format!("{n}/{}", e.file_name().to_string_lossy()), v);
            }
        } else {
            v.push((p.to_path_buf(), n));
        }
    }
    let mut v = Vec::new();
    for r in rutas {
        // Un ZIP no se puede meter dentro de si mismo.
        if *r == a || a.starts_with(r) {
            return Err(tr("No se puede meter un comprimido dentro de sí mismo.").into());
        }
        let n = r.file_name().unwrap_or_default().to_string_lossy().to_string();
        juntar(r, if d.is_empty() { n } else { format!("{d}/{n}") }, &mut v);
    }
    reescribir(&a, &|_| false, &v).map(|_| rutas.len())
}

/// Saca del ZIP lo elegido, para siempre.
pub fn quitar(rutas: &[PathBuf]) -> Result<usize, String> {
    let partes: Vec<(PathBuf, String)> = rutas.iter().filter_map(|r| partir(r)).filter(|p| !p.1.is_empty()).collect();
    let Some((a, _)) = partes.first().cloned() else { return Ok(0) };
    reescribir(&a, &|n| partes.iter().any(|p| p.0 == a && bajo(n, &p.1)), &[]).map(|_| partes.len())
}

/// Si el comprimido vino de internet, lo de adentro tambien: asi Windows avisa igual al abrirlo.
fn heredar_marca(de: &Path, a: &Path, nivel: u32) {
    let zona = |p: &Path| {
        let mut z = p.as_os_str().to_owned();
        z.push(":Zone.Identifier");
        PathBuf::from(z)
    };
    let Ok(marca) = std::fs::read(zona(de)) else { return };
    for e in std::fs::read_dir(a).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            if nivel < 30 {
                heredar_marca(de, &p, nivel + 1);
            }
        } else {
            let _ = std::fs::write(zona(&p), &marca);
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::io::Write;

    #[test]
    fn recorre_y_saca() {
        let d = std::env::temp_dir().join(format!("vantel-dentro-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let z = d.join("Mis cosas.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (n, c) in [("leeme.txt", "hola"), ("fotos/playa/1.jpg", "uno"), ("fotos/2.jpg", "dos"), ("../fuera.txt", "malo"), ("ñandú/á.txt", "tilde")] {
            w.start_file(n, o).unwrap();
            w.write_all(c.as_bytes()).unwrap();
        }
        w.add_directory("vacia/", o).unwrap();
        w.finish().unwrap();
        let nombres = |p: &Path| leer(p).unwrap().iter().map(|i| format!("{}{}", i.nombre, if i.dir { "/" } else { "" })).collect::<Vec<_>>();
        assert_eq!(nombres(&z), ["fotos/", "leeme.txt", "vacia/", "ñandú/"]);
        assert_eq!(nombres(&z.join("fotos")), ["2.jpg", "playa/"]);
        assert!(nombres(&z.join("vacia")).is_empty());
        assert!(leer(&z.join("no existe")).is_err());
        assert!(es_carpeta(&z) && es_carpeta(&z.join("fotos").join("playa")) && !es_carpeta(&z.join("leeme.txt")) && !es_carpeta(&d));
        assert!(mirando(&z) && !adentro(&z) && adentro(&z.join("leeme.txt")) && !mirando(&d));
        // Una carpeta de verdad que se llama como un comprimido no lo es.
        std::fs::create_dir_all(d.join("raro.zip")).unwrap();
        assert!(!mirando(&d.join("raro.zip")));
        std::fs::write(format!("{}:Zone.Identifier", z.display()), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
        let v = sacar(&[z.join("fotos").join("playa"), z.join("leeme.txt")]).unwrap();
        assert_eq!(std::fs::read_to_string(v[0].join("1.jpg")).unwrap(), "uno");
        assert_eq!(std::fs::read_to_string(&v[1]).unwrap(), "hola");
        assert!(std::fs::read_to_string(format!("{}:Zone.Identifier", v[1].display())).unwrap().contains("ZoneId=3"));
        assert!(!v[1].parent().unwrap().join("fotos").exists());
        assert_eq!(peso(&[z.join("fotos")]), 6);
        let _ = std::fs::remove_dir_all(v[1].parent().unwrap());
        // Lo mismo con 7z y tar.
        std::fs::create_dir_all(d.join("orig").join("sub")).unwrap();
        std::fs::write(d.join("orig").join("sub").join("b ñ.txt"), "be").unwrap();
        std::fs::write(d.join("orig").join("a.txt"), "a").unwrap();
        for f in [empaque::Formato::SieteZ, empaque::Formato::TarZst, empaque::Formato::Tar] {
            let p = d.join(format!("x.{}", f.ext()));
            empaque::crear(&p, &[d.join("orig")], &empaque::Opciones { formato: f, nivel: empaque::Nivel::Normal, clave: None, partes: None, diccionario: None }).unwrap();
            assert_eq!(nombres(&p.join("orig")), ["a.txt", "sub/"], "{f:?}");
            let v = sacar(&[p.join("orig").join("sub")]).unwrap();
            assert_eq!(std::fs::read_to_string(v[0].join("b ñ.txt")).unwrap(), "be");
            let _ = std::fs::remove_dir_all(v[0].parent().unwrap());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn cambia_un_zip_sin_tocar_lo_demas() {
        let d = std::env::temp_dir().join(format!("vantel-meter-{}", std::process::id()));
        std::fs::create_dir_all(d.join("carpeta").join("sub")).unwrap();
        let z = d.join("a.zip");
        let mut w = zip::ZipWriter::new(std::fs::File::create(&z).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (n, c) in [("uno.txt", "uno"), ("fotos/1.jpg", "1"), ("fotos/2.jpg", "2"), ("fotos2/x", "x")] {
            w.start_file(n, o).unwrap();
            w.write_all(c.as_bytes()).unwrap();
        }
        w.finish().unwrap();
        std::fs::write(d.join("carpeta").join("sub").join("ñ.txt"), "nuevo").unwrap();
        std::fs::write(d.join("uno.txt"), "cambiado").unwrap();
        assert!(se_edita(&z.join("fotos")) && !se_edita(&d));
        meter(&z.join("fotos"), &[d.join("carpeta")]).unwrap();
        meter(&z, &[d.join("uno.txt")]).unwrap();
        let leer_ = |p: PathBuf| std::fs::read_to_string(&sacar(&[p]).unwrap()[0]).unwrap();
        assert_eq!(leer_(z.join("fotos").join("carpeta").join("sub").join("ñ.txt")), "nuevo");
        assert_eq!((leer_(z.join("uno.txt")), leer_(z.join("fotos").join("2.jpg"))), ("cambiado".into(), "2".into()));
        // «fotos» se va entera; «fotos2» no es lo mismo.
        quitar(&[z.join("fotos")]).unwrap();
        assert_eq!(leer(&z).unwrap().iter().map(|i| i.nombre.clone()).collect::<Vec<_>>(), ["fotos2", "uno.txt"]);
        assert!(meter(&z, &[z.clone()]).is_err() && meter(&z, &[d.clone()]).is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3, "quedo un archivo a medio hacer");
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Un RAR de verdad: VANTEL_RAR=… cargo test rar_de_verdad -- --ignored --nocapture
    #[test]
    #[ignore]
    fn rar_de_verdad() {
        let z = PathBuf::from(std::env::var("VANTEL_RAR").unwrap());
        let v = leer(&z).unwrap();
        for i in v.iter().take(20) {
            println!("{} {} {} {:?}", i.nombre, i.dir, i.tam, i.fecha.map(|f| super::super::datos::fecha(Some(f))));
        }
        println!("{:?}", sacar(&[v[0].ruta.clone()]));
    }
}

//! Pruebas del motor contra un servidor en este mismo equipo.

use super::hls::{leer, unir, Lista};
use super::motor::*;
use super::nombres::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;

/// Servidor minimo: entiende rangos y puede cortar a la mitad una de cada `corta_cada` respuestas.
fn servidor(rutas: Vec<(&'static str, Vec<u8>)>, rangos: bool, corta_cada: usize) -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let dir = format!("http://{}", l.local_addr().unwrap());
    let rutas = Arc::new(rutas);
    let pedidos = Arc::new(AtomicU64::new(0));
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (rutas, pedidos) = (rutas.clone(), pedidos.clone());
            std::thread::spawn(move || {
                let mut r = BufReader::new(c.try_clone().unwrap());
                let mut c = c;
                let (mut primera, mut rango, mut navegador) = (String::new(), None, false);
                if r.read_line(&mut primera).unwrap_or(0) == 0 {
                    return;
                }
                loop {
                    let mut l = String::new();
                    if r.read_line(&mut l).unwrap_or(0) == 0 || l.trim().is_empty() {
                        break;
                    }
                    navegador |= l.to_lowercase().starts_with("user-agent: mozilla");
                    if let Some(v) = l.to_lowercase().strip_prefix("range: bytes=") {
                        let (a, b) = v.trim().split_once('-').unwrap();
                        rango = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().ok()));
                    }
                }
                let n = pedidos.fetch_add(1, Relaxed) as usize + 1;
                let ruta = primera.split(' ').nth(1).unwrap_or("/").to_string();
                let Some((_, d)) = rutas.iter().find(|x| x.0 == ruta.split('?').next().unwrap()) else {
                    let _ = c.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    return;
                };
                // Como Cloudflare: a lo que dice ser un navegador le pide una verificacion.
                if navegador && ruta.starts_with("/sin-navegador") {
                    let _ = c.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                    return;
                }
                let (cab, cuerpo) = match rango.filter(|_| rangos) {
                    Some((a, _)) if a >= d.len() => ("416 Range Not Satisfiable".to_string(), &d[..0]),
                    Some((a, b)) => {
                        let b = b.map(|b| b + 1).unwrap_or(d.len()).min(d.len());
                        (format!("206 Partial Content\r\nContent-Range: bytes {a}-{}/{}", b - 1, d.len()), &d[a..b])
                    }
                    None => ("200 OK".into(), &d[..]),
                };
                let _ = c.write_all(format!("HTTP/1.1 {cab}\r\nContent-Length: {}\r\nETag: \"x1\"\r\nContent-Type: {}\r\nConnection: close\r\n\r\n", cuerpo.len(), if d.starts_with(b"<") { "text/html; charset=utf-8" } else { "application/octet-stream" }).as_bytes());
                let tope = if corta_cada > 0 && n % corta_cada == 0 { cuerpo.len() / 2 } else { cuerpo.len() };
                let _ = c.write_all(&cuerpo[..tope]);
            });
        }
    });
    dir
}

fn azar(n: usize) -> Vec<u8> {
    let mut x = 0x1234_5678_9abc_def0u64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

fn carpeta(n: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("vantel-desc-{n}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn motor(d: &Path) -> Arc<Motor> {
    let m = Motor::abrir(d.join("lista.json"));
    m.poner_opciones(Opciones { carpeta: d.to_path_buf(), ..Default::default() });
    m
}

fn esperar(m: &Motor, id: u64) -> Datos {
    for _ in 0..600 {
        let d = m.lista().iter().map(|t| t.datos()).find(|d| d.id == id).unwrap();
        if matches!(d.estado, Estado::Lista | Estado::Error | Estado::Pagina | Estado::Elegir) {
            return d;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("no termino: {:?}", m.lista()[0].datos());
}

#[test]
fn sitio_que_rechaza_navegadores() {
    let dir = carpeta("propio");
    let datos = azar(3_000_000);
    let url = servidor(vec![("/sin-navegador.iso", datos.clone())], true, 0);
    let m = motor(&dir);
    let id = m.agregar(&format!("{url}/sin-navegador.iso"), None, None, "").unwrap();
    let d = esperar(&m, id);
    assert_eq!(d.estado, Estado::Lista, "{}", d.error);
    assert!(std::fs::read(dir.join("sin-navegador.iso")).unwrap() == datos);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn por_partes_con_cortes() {
    let dir = carpeta("partes");
    let datos = azar(12_345_678);
    let url = servidor(vec![("/mi%20archivo.bin", datos.clone())], true, 3);
    let m = motor(&dir);
    let id = m.agregar(&format!("{url}/mi%20archivo.bin?x=1"), None, None, "").unwrap();
    let d = esperar(&m, id);
    assert_eq!(d.estado, Estado::Lista, "{}", d.error);
    assert_eq!(d.nombre, "mi archivo.bin");
    assert!(std::fs::read(d.destino()).unwrap() == datos);
    assert!(std::fs::read_to_string(dir.join("mi archivo.bin:Zone.Identifier")).unwrap().contains("ZoneId=3"));
    // Otra vez: no pisa la primera.
    let id = m.agregar(&format!("{url}/mi%20archivo.bin"), None, None, "").unwrap();
    assert_eq!(esperar(&m, id).nombre, "mi archivo (2).bin");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn pausa_y_reanuda_tras_cerrar() {
    let dir = carpeta("pausa");
    let datos = azar(6_000_000);
    let url = servidor(vec![("/a.zip", datos.clone())], true, 0);
    let m = motor(&dir);
    m.poner_opciones(Opciones { carpeta: dir.clone(), limite_kb: 2000, conexiones: 4, ..Default::default() });
    let id = m.agregar(&format!("{url}/a.zip"), None, None, "").unwrap();
    for _ in 0..400 {
        if m.lista()[0].datos().bajado > 1_000_000 {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    m.cerrar();
    let antes = m.lista()[0].datos();
    assert!(antes.bajado > 1_000_000 && antes.bajado < 6_000_000, "{}", antes.bajado);
    let m = Motor::abrir(dir.join("lista.json"));
    let ahora = m.lista()[0].datos().bajado;
    assert!(ahora >= antes.bajado, "se perdió avance: {ahora} de {}", antes.bajado);
    m.poner_opciones(Opciones { carpeta: dir.clone(), ..Default::default() });
    let d = esperar(&m, id);
    assert_eq!(d.estado, Estado::Lista, "{}", d.error);
    assert!(std::fs::read(d.destino()).unwrap() == datos);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Guardan a la vez el reloj, cada descarga que termina y el cierre: en el disco queda siempre lo ultimo.
#[test]
fn guardar_a_la_vez_no_retrocede() {
    let dir = carpeta("guardar");
    let m = motor(&dir);
    llave(&m.tareas).push(Tarea::nueva(Datos { id: 1, nombre: "a.zip".into(), carpeta: dir.clone(), estado: Estado::Pausada, ..Default::default() }));
    let t = m.lista()[0].clone();
    for vuelta in 1..=60u64 {
        std::thread::scope(|s| {
            for _ in 0..4 {
                s.spawn(|| {
                    for _ in 0..3 {
                        llave(&t.d).bajado += 1;
                        m.guardar();
                    }
                });
            }
        });
        let g: Guardado = serde_json::from_slice(&std::fs::read(dir.join("lista.json")).unwrap()).unwrap();
        assert_eq!(g.tareas[0].bajado, vuelta * 12);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sin_rangos_y_404() {
    let dir = carpeta("simple");
    let datos = azar(900_000);
    let url = servidor(vec![("/b.txt", datos.clone()), ("/vacio.txt", vec![])], false, 0);
    let m = motor(&dir);
    let a = m.agregar(&format!("{url}/b.txt"), None, None, "").unwrap();
    let b = m.agregar(&format!("{url}/nada.txt"), None, None, "").unwrap();
    let c = m.agregar(&format!("{url}/vacio.txt"), None, None, "").unwrap();
    assert!(std::fs::read(esperar(&m, a).destino()).unwrap() == datos);
    let e = esperar(&m, b);
    assert_eq!(e.estado, Estado::Error);
    assert!(!e.error.is_empty());
    let d = esperar(&m, c);
    assert_eq!((d.estado, d.total), (Estado::Lista, 0), "{}", d.error);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn video_por_trozos() {
    use aes::cipher::{generic_array::GenericArray, BlockEncrypt, KeyInit};
    let dir = carpeta("hls");
    let clave: [u8; 16] = *b"0123456789abcdef";
    let trozos: Vec<Vec<u8>> = (0..5).map(|i| azar(50_000 + i * 7)).collect();
    // Cifra CBC con relleno PKCS7 y el numero de secuencia como vector inicial.
    let cifrar = |i: usize| {
        let mut d = trozos[i].clone();
        let r = 16 - d.len() % 16;
        d.extend(vec![r as u8; r]);
        let c = aes::Aes128::new(&clave.into());
        let mut p = (7 + i as u128).to_be_bytes();
        for b in d.chunks_exact_mut(16) {
            b.iter_mut().zip(p).for_each(|(x, y)| *x ^= y);
            c.encrypt_block(GenericArray::from_mut_slice(b));
            p.copy_from_slice(b);
        }
        d
    };
    let maestra = "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=100,CODECS=\"a,b\"\nbaja/l.m3u8\n#EXT-X-STREAM-INF:CODECS=\"a,b\",BANDWIDTH=900\nalta/l.m3u8\n";
    let lista = "#EXTM3U\n#EXT-X-MEDIA-SEQUENCE:7\n#EXT-X-KEY:METHOD=AES-128,URI=\"/k\"\n#EXTINF:4,\n../t0.ts\n#EXTINF:4,\n/t1.ts\n#EXTINF:4,\n/t2.ts\n#EXTINF:4,\n/t3.ts\n#EXTINF:4,\n/t4.ts\n#EXT-X-ENDLIST\n";
    let url = servidor(vec![("/v/peli.m3u8", maestra.into()), ("/v/alta/l.m3u8", lista.into()), ("/k", clave.to_vec()), ("/v/t0.ts", cifrar(0)), ("/t1.ts", cifrar(1)), ("/t2.ts", cifrar(2)), ("/t3.ts", cifrar(3)), ("/t4.ts", cifrar(4))], true, 0);
    let m = motor(&dir);
    let id = m.agregar(&format!("{url}/v/peli.m3u8"), None, None, "").unwrap();
    let d = esperar(&m, id);
    assert_eq!(d.estado, Estado::Lista, "{}", d.error);
    assert_eq!(d.nombre, "peli.ts");
    assert!(std::fs::read(d.destino()).unwrap() == trozos.concat());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn listas_raras() {
    assert!(leer("http://a/b.m3u8", "<html>").is_err());
    assert!(leer("http://a/b.m3u8", "#EXTM3U\n#EXTINF:3,\na.ts\n").is_err());
    assert!(leer("http://a/b.m3u8", "#EXTM3U\n#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"x\"\n#EXTINF:3,\na.ts\n#EXT-X-ENDLIST").is_err());
    let Ok(Lista::Trozos(v)) = leer("http://a/b.m3u8", "#EXTM3U\n#EXT-X-BYTERANGE:10@5\na.ts\n#EXT-X-BYTERANGE:7\na.ts\n#EXT-X-ENDLIST") else { panic!() };
    assert_eq!(v.len(), 2);
    assert!(format!("{:?}", v[1]).contains("Some((15, 22))"));
}

#[test]
fn nombres() {
    assert_eq!(nombre_de_url("https://x.cl/a/Canci%C3%B3n%20uno.mp3?t=1#z"), "Canción uno.mp3");
    assert_eq!(nombre_de_cabecera("attachment; filename=\"viejo.txt\"; filename*=UTF-8''a%20%C3%B1.txt").unwrap(), "a ñ.txt");
    assert_eq!(nombre_de_cabecera("attachment; filename=\"a;b.txt\"").unwrap(), "a;b.txt");
    assert_eq!(limpiar("..\\..\\windows\\x.exe"), ".._.._windows_x.exe");
    assert_eq!(limpiar("CON.txt"), "_CON.txt");
    assert_eq!(limpiar("  "), "descarga");
    assert_eq!(unir("https://a.b/c/d/e.m3u8?x=/1", "../f.ts"), "https://a.b/c/f.ts");
    assert_eq!(unir("https://a.b/c/d.m3u8", "/f.ts"), "https://a.b/f.ts");
    assert_eq!(unir("https://a.b/c/d.m3u8", "//z.y/f.ts"), "https://z.y/f.ts");
    assert!(es_enlace("https://a.cl/x") && !es_enlace("file:///c:/x") && !es_enlace("https://a b"));
}

/// Contra un servidor de verdad. Se corre a mano: `cargo test en_la_red -- --ignored`.
#[test]
#[ignore = "necesita internet"]
fn en_la_red() {
    let dir = carpeta("red");
    let m = motor(&dir);
    let t = std::time::Instant::now();
    let id = m.agregar("https://github.com/BurntSushi/ripgrep/releases/download/14.1.1/ripgrep-14.1.1-x86_64-pc-windows-msvc.zip", None, None, "").unwrap();
    let d = esperar(&m, id);
    println!("{:?} {} {} bytes, por partes: {}, {:?} {}", d.estado, d.nombre, d.total, d.reanudable, t.elapsed(), d.error);
    assert_eq!(d.estado, Estado::Lista);
    let z = zip::ZipArchive::new(std::fs::File::open(d.destino()).unwrap()).unwrap();
    assert!(z.len() > 3);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Un enlace a una pagina no se guarda como «.html»: se busca el archivo, o se pide elegirlo.
#[test]
fn pagina_en_vez_de_archivo() {
    let d = carpeta("pagina");
    let zip = azar(50_000);
    let dir = servidor(
        vec![
            ("/d/uno", b"<html><img src='logo.png'><a href='/f/juego.zip'>Descargar</a></html>".to_vec()),
            ("/d/nada", b"<html><script src='app.js'></script></html>".to_vec()),
            ("/d/varios", b"<a href='/f/juego.zip'>a</a><a href='/f/otro.zip'>b</a>".to_vec()),
            ("/manual.html", b"<html>manual</html>".to_vec()),
            ("/f/juego.zip", zip.clone()),
        ],
        true,
        0,
    );
    let m = motor(&d);
    let bajar = |u: &str| {
        let id = m.agregar(&format!("{dir}{u}"), None, None, "").unwrap();
        esperar(&m, id)
    };
    let x = bajar("/d/uno");
    assert_eq!((x.estado, x.nombre.as_str()), (Estado::Lista, "juego.zip"), "{}", x.error);
    assert!(std::fs::read(d.join("juego.zip")).unwrap() == zip);
    // Con varios se ofrece la lista, y lo elegido queda en una carpeta con su nombre.
    let x = bajar("/d/varios");
    assert_eq!((x.estado, x.elementos.iter().map(|e| e.nombre.as_str()).collect::<Vec<_>>()), (Estado::Elegir, vec!["juego.zip", "otro.zip"]));
    let t = m.lista().into_iter().find(|t| t.datos().id == x.id).unwrap();
    m.aceptar(&t, &[0], d.join("aparte"));
    let n = m.lista()[0].datos().id;
    assert_eq!(esperar(&m, n).estado, Estado::Lista);
    assert!(std::fs::read(d.join("aparte").join("varios").join("juego.zip")).unwrap() == zip);
    assert!(!m.lista().iter().any(|t| t.datos().id == x.id));
    let x = bajar("/d/nada");
    assert!(x.estado == Estado::Pagina && !d.join("nada.html").exists());
    // Si la persona quiere la pagina misma, se guarda.
    let t = m.lista().into_iter().find(|t| t.datos().id == x.id).unwrap();
    llave(&t.d).guardar_pagina = true;
    m.seguir(&t);
    let x = esperar(&m, x.id);
    assert_eq!((x.estado, x.nombre.as_str()), (Estado::Lista, "nada.html"));
    assert!(bajar("/manual.html").estado == Estado::Lista);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn reconoce_magnets() {
    use super::torrent::*;
    let m = "magnet:?xt=urn:btih:0123456789012345678901234567890123456789&dn=Una+pel%C3%ADcula&tr=udp://x";
    assert!(es_magnet(m) && se_baja(m) && !es_magnet("magnet:?dn=x"));
    assert_eq!(nombre_de_magnet(m).as_deref(), Some("Una película"));
    assert!(!se_baja("C:\\no-existe.torrent"));
}

/// Un torrent de verdad: VANTEL_TORRENT=<enlace o magnet> cargo test torrent_en_la_red -- --ignored --nocapture
#[test]
#[ignore = "necesita internet"]
fn torrent_en_la_red() {
    let d = carpeta("torrent");
    let m = motor(&d);
    let id = m.agregar(&std::env::var("VANTEL_TORRENT").unwrap(), None, None, "").unwrap();
    let mut cortado = false;
    for k in 0..1200 {
        let t = m.lista().into_iter().find(|t| t.datos().id == id).unwrap();
        let x = t.datos();
        if k % 20 == 0 {
            println!("{:?} «{}» {}/{} con {} equipos, {} KB/s {}", x.estado, x.nombre, x.bajado, x.total, t.conexiones.load(Relaxed), t.velocidad.load(Relaxed) / 1024, x.error);
        }
        if x.estado == Estado::Elegir {
            for (i, e) in x.elementos.iter().enumerate() {
                println!("  {i}: {} ({})", e.nombre, e.tam);
            }
            // VANTEL_ELEGIR=0,2 elige esos; sin eso, todos.
            let v: Vec<usize> = std::env::var("VANTEL_ELEGIR").map(|s| s.split(',').map(|n| n.parse().unwrap()).collect()).unwrap_or_else(|_| (0..x.elementos.len()).collect());
            m.aceptar(&t, &v, d.join("elegida"));
        }
        // Se corta a medio camino para ver que sigue donde iba.
        if !cortado && x.total > 0 && x.bajado > x.total / 5 && x.estado == Estado::Bajando {
            cortado = true;
            m.pausar(&t);
            std::thread::sleep(Duration::from_secs(3));
            println!("pausado en {}", t.datos().bajado);
            m.seguir(&t);
        }
        if matches!(x.estado, Estado::Lista | Estado::Error) {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let x = m.lista()[0].datos();
    for e in std::fs::read_dir(x.destino()).into_iter().flatten().flatten() {
        println!("  quedó {:?} ({})", e.file_name(), e.metadata().unwrap().len());
    }
    if let Ok(b) = std::fs::read(x.destino()) {
        println!("{} bytes, empieza con {:02x?} y termina con {:02x?}", b.len(), &b[..8.min(b.len())], &b[b.len().saturating_sub(8)..]);
        if let Some(c) = std::env::var_os("VANTEL_COPIA") {
            std::fs::write(c, b).unwrap();
        }
    }
    println!("fin: {:?} {}; en la carpeta: {:?}", x.estado, x.error, std::fs::read_dir(&d).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
    assert!(x.estado == Estado::Lista && x.destino().exists());
    let _ = std::fs::remove_dir_all(&d);
}

/// Que hay en un enlace, sin bajar nada: VANTEL_ENLACE=… cargo test mira_un_enlace -- --ignored --nocapture
#[test]
#[ignore = "necesita internet"]
fn mira_un_enlace() {
    let d = carpeta("mira");
    let m = motor(&d);
    let t0 = std::time::Instant::now();
    let id = m.agregar(&std::env::var("VANTEL_ENLACE").unwrap(), None, None, "").unwrap();
    let x = loop {
        let x = m.lista().iter().map(|t| t.datos()).find(|d| d.id == id).unwrap();
        if !matches!(x.estado, Estado::EnCola | Estado::Bajando) || x.bajado > 100_000 || t0.elapsed() > Duration::from_secs(60) {
            break x;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    println!("{:?} «{}» {} en {:.1} s {}", x.estado, x.nombre, x.total, t0.elapsed().as_secs_f32(), x.error);
    for e in x.elementos.iter().take(30) {
        println!("  {} ({}) cookies {}", e.nombre, e.tam, e.cookies.len());
    }
    m.cerrar();
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn por_ftp_y_sigue_donde_quedo() {
    let dir = carpeta("ftp");
    let datos = azar(1_500_000);
    let p = super::ftp::pruebas::servidor(datos.clone());
    let m = motor(&dir);
    let id = m.agregar(&format!("ftp://ana:secreta@127.0.0.1:{p}/pub/mi%20libro.pdf"), None, None, "").unwrap();
    let d = esperar(&m, id);
    // El primer intento se corta a la mitad.
    assert_eq!((d.estado, d.bajado), (Estado::Error, 750_000), "{}", d.error);
    m.seguir(&m.lista()[0]);
    let d = esperar(&m, id);
    assert_eq!(d.estado, Estado::Lista, "{}", d.error);
    assert_eq!(d.nombre, "mi libro.pdf");
    assert!(std::fs::read(d.destino()).unwrap() == datos);
    // La clave no queda escrita en la marca del archivo.
    assert!(!std::fs::read_to_string(format!("{}:Zone.Identifier", d.destino().display())).unwrap().contains("secreta"));
    let id = m.agregar(&format!("ftp://ana:otra@127.0.0.1:{p}/x.bin"), None, None, "").unwrap();
    assert!(esperar(&m, id).error.contains("ftp://"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sha_horario_y_usuario() {
    let dir = carpeta("sha");
    let datos = azar(200_000);
    let url = servidor(vec![("/a.bin", datos.clone()), ("/b.bin", datos.clone())], true, 0);
    let m = motor(&dir);
    std::fs::write(dir.join("igual"), &datos).unwrap();
    let bueno = super::motor::sha256(&dir.join("igual")).unwrap();
    assert_eq!(super::motor::sha_limpio(&format!("  {} *a.bin\r\n", bueno.to_uppercase())), Some(bueno.clone()));
    assert_eq!(super::motor::sha_limpio("abc"), None);
    m.poner_opciones(Opciones { simultaneas: 0, horario: true, desde: 0, hasta: 0, ..m.opciones() });
    for (n, sha, fin) in [("a", bueno.clone(), Estado::Lista), ("b", "0".repeat(64), Estado::Error)] {
        // Se escribe antes de que alcance a terminar.
        let id = {
            m.poner_opciones(Opciones { horario: true, desde: 25, hasta: 26, ..m.opciones() });
            let id = m.agregar(&format!("{url}/{n}.bin"), None, None, "").unwrap();
            m.lista()[0].d.lock().unwrap().sha = sha;
            id
        };
        std::thread::sleep(Duration::from_millis(700));
        // Fuera de hora no baja nada.
        assert_eq!(m.lista()[0].datos().estado, Estado::EnCola);
        m.poner_opciones(Opciones { horario: false, ..m.opciones() });
        let d = esperar(&m, id);
        assert_eq!((d.estado, d.calza), (fin, Some(fin == Estado::Lista)), "{}", d.error);
    }
    let o = |desde, hasta| Opciones { horario: true, desde, hasta, ..Default::default() };
    assert_eq!([22, 23, 3, 7].map(|h| o(23, 7).es_hora(h)), [false, true, true, false]);
    assert_eq!([8, 9, 12].map(|h| o(9, 12).es_hora(h)), [false, true, false]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Un video de verdad con el sonido en otra lista: queda un solo MP4 con los dos.
#[test]
fn hls_con_sonido_aparte() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let (Some(v), Some(a)) = (crate::medios::muestra("mp4"), crate::medios::muestra("mp3")) else { return eprintln!("saltada: faltan muestras") };
    let dir = carpeta("aparte");
    let maestra = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"s\",NAME=\"es\",DEFAULT=YES,URI=\"son.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=900,AUDIO=\"s\"\nvid.m3u8\n";
    let l = |n: &str| format!("#EXTM3U\n#EXTINF:4,\n{n}\n#EXT-X-ENDLIST\n").into_bytes();
    let url = servidor(vec![("/peli.m3u8", maestra.into()), ("/vid.m3u8", l("v.mp4")), ("/son.m3u8", l("a.mp3")), ("/v.mp4", std::fs::read(v).unwrap()), ("/a.mp3", std::fs::read(a).unwrap())], true, 0);
    let m = motor(&dir);
    let id = m.agregar(&format!("{url}/peli.m3u8"), None, None, "").unwrap();
    let d = esperar(&m, id);
    assert_eq!((d.estado, d.nombre.as_str()), (Estado::Lista, "peli.mp4"), "{}", d.error);
    assert!(crate::convertir::medios::sonoridad(&d.destino()).is_some(), "sin sonido");
    assert!(crate::convertir::medios::Miniaturas::abrir(&d.destino(), 100).and_then(|m| m.en(1.0)).is_some(), "sin imagen");
    // No quedan pedazos.
    assert_eq!(std::fs::read_dir(&dir).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x != "json")).count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

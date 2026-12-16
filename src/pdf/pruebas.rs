//! Pruebas con PDF armados a mano. Necesitan `pdfium.dll` junto al ejecutable de pruebas; si no
//! esta, se saltan.

use super::extra::{Destino, Origen};
use super::gotoe::Paso;
use super::motor::{guardar, Historia};
use super::pdfium::{disponible, Documento};

/// Un PDF a partir de sus objetos (el 1 es el catalogo).
fn armar(objetos: &[Vec<u8>]) -> Vec<u8> {
    let mut b = b"%PDF-1.7\n".to_vec();
    let mut pos = Vec::new();
    for (i, o) in objetos.iter().enumerate() {
        pos.push(b.len());
        b.extend(format!("{} 0 obj\n", i + 1).bytes());
        b.extend(o);
        b.extend(b"\nendobj\n");
    }
    let x = b.len();
    b.extend(format!("xref\n0 {}\n0000000000 65535 f \n", pos.len() + 1).bytes());
    for p in &pos {
        b.extend(format!("{p:010} 00000 n \n").bytes());
    }
    b.extend(format!("trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{x}\n%%EOF", pos.len() + 1).bytes());
    b
}

fn flujo(dic: &str, datos: &[u8]) -> Vec<u8> {
    let mut v = format!("<<{dic}/Length {}>>\nstream\n", datos.len()).into_bytes();
    v.extend(datos);
    v.extend(b"\nendstream");
    v
}

/// Una pagina con `texto` y, si se da, otro PDF adentro llamado `hijo.pdf` con un enlace en la
/// pagina y una entrada en el indice que llevan a el.
fn pdf(texto: &str, hijo: Option<&[u8]>) -> Vec<u8> {
    let s = |t: &str| t.as_bytes().to_vec();
    let (cat, an) = if hijo.is_some() { ("/Names<</EmbeddedFiles<</Names[(hijo.pdf) 6 0 R]>>>>/Outlines 8 0 R", "/Annots[10 0 R 11 0 R 12 0 R]") } else { ("", "") };
    let mut o = vec![
        s(&format!("<</Type/Catalog/Pages 2 0 R{cat}>>")),
        s("<</Type/Pages/Kids[3 0 R]/Count 1>>"),
        s(&format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Resources<</Font<</F1 5 0 R>>>>/Contents 4 0 R{an}>>")),
        flujo("", format!("BT /F1 20 Tf 100 700 Td ({texto}) Tj ET").as_bytes()),
        s("<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>"),
    ];
    if let Some(h) = hijo {
        let ir = "/A<</S/GoToE/T<</R/C/N(hijo.pdf)>>>>";
        o.push(s("<</Type/Filespec/F(hijo.pdf)/UF(hijo.pdf)/EF<</F 7 0 R>>>>"));
        o.push(flujo("/Type/EmbeddedFile", h));
        o.push(s("<</Type/Outlines/First 9 0 R/Last 9 0 R/Count 1>>"));
        o.push(s(&format!("<</Title(Ver anexo)/Parent 8 0 R{ir}>>")));
        o.push(s(&format!("<</Type/Annot/Subtype/Link/Rect[100 600 300 640]{ir}>>")));
        o.push(s("<</Type/Annot/Subtype/Link/Rect[100 500 300 540]/A<</S/GoToR/F(otro.pdf)/D[0/Fit]>>>>"));
        o.push(s("<</Type/Annot/Subtype/Link/Rect[100 400 300 440]/A<</S/URI/URI(https://ejemplo.cl)>>>>"));
    }
    armar(&o)
}

fn abrir(b: &[u8]) -> Documento {
    Documento::de_bytes(b.to_vec(), "").unwrap_or_else(|e| panic!("no abrio: {e:?}"))
}

#[test]
fn indice_y_enlaces_llevan_al_documento_de_adentro() {
    if !disponible() {
        return eprintln!("sin pdfium.dll: prueba saltada");
    }
    let d = abrir(&pdf("Principal", Some(&pdf("Anexo", None))));
    let camino = Destino::Camino(vec![Paso::Baja("hijo.pdf".into())]);
    assert_eq!(d.adjuntos(), vec!["hijo.pdf".to_string()]);
    assert_eq!(d.indice()[0].titulo, "Ver anexo");
    assert_eq!(d.indice()[0].destino, camino);
    let e = d.enlaces(0);
    assert_eq!(e.len(), 3);
    assert_eq!(e[0].1, camino);
    assert_eq!(e[1].1, Destino::Archivo("otro.pdf".into()));
    assert_eq!(e[2].1, Destino::Web("https://ejemplo.cl".into()));
    // El rectangulo [100 600 300 640] en una pagina de 600 x 800, medido desde arriba.
    for (a, b) in e[0].0.iter().zip([100.0 / 600.0, 160.0 / 800.0, 300.0 / 600.0, 200.0 / 800.0]) {
        assert!((a - b).abs() < 0.002, "{:?}", e[0].0);
    }
}

#[test]
fn editar_texto_cambia_agrega_y_quita() {
    if !disponible() {
        return eprintln!("sin pdfium.dll: prueba saltada");
    }
    let d = abrir(&pdf("Hola mundo", None));
    let (x, y) = (120.0 / 600.0, 93.0 / 800.0);
    let t = d.texto_en(0, x, y).unwrap();
    assert_eq!(t.texto, "Hola mundo");
    d.poner_texto(0, t.objeto, "Año nuevo", x, y).unwrap();
    // Un punto sin texto: se agrega.
    let vacio = d.texto_en(0, 0.3, 0.6).unwrap();
    assert!(vacio.objeto.is_none());
    d.poner_texto(0, None, "Agregado", 0.3, 0.6).unwrap();
    let d = abrir(&d.bytes().unwrap());
    let s = d.texto_pagina(0);
    assert!(s.contains("Año nuevo") && s.contains("Agregado") && !s.contains("Hola"), "{s:?}");
    // Vacio: se quita.
    let t = d.texto_en(0, x, y).unwrap();
    assert!(t.objeto.is_some());
    d.poner_texto(0, t.objeto, "", x, y).unwrap();
    let s = abrir(&d.bytes().unwrap()).texto_pagina(0);
    assert!(!s.contains("nuevo") && s.contains("Agregado"), "{s:?}");
}

#[test]
fn deshacer_y_rehacer_de_a_un_cambio() {
    if !disponible() {
        return eprintln!("sin pdfium.dll: prueba saltada");
    }
    let mut d = abrir(&pdf("Base", None));
    let mut h = Historia::default();
    for t in ["Primero", "Segundo", "Tercero"] {
        h.anotar(d.bytes().unwrap(), Some(0));
        d.poner_texto(0, None, t, 0.3, 0.5).unwrap();
    }
    let mut mover = |d: &mut Documento, adelante: bool| {
        let (b, p) = h.mover(adelante, d.bytes().unwrap()).unwrap();
        assert_eq!(p, Some(0));
        *d = abrir(&b);
        (d.texto_pagina(0), h.sucio(), h.pasos())
    };
    let (s, sucio, pasos) = mover(&mut d, false);
    assert!(s.contains("Segundo") && !s.contains("Tercero") && sucio && pasos == (2, 1), "{s:?}");
    let (s, _, _) = mover(&mut d, false);
    assert!(s.contains("Primero") && !s.contains("Segundo"), "{s:?}");
    // De vuelta al principio: ya no hay cambios por guardar.
    let (s, sucio, pasos) = mover(&mut d, false);
    assert!(s.contains("Base") && !s.contains("Primero") && !sucio && pasos == (0, 3), "{s:?}");
    let (s, sucio, _) = mover(&mut d, true);
    assert!(s.contains("Primero") && !s.contains("Segundo") && sucio, "{s:?}");
    // Un cambio nuevo descarta lo que quedaba por rehacer.
    h.anotar(d.bytes().unwrap(), Some(0));
    assert_eq!(h.pasos(), (2, 0));
    h.se_guardo();
    assert!(!h.sucio());
}

#[test]
fn lo_agregado_se_reconoce_se_mueve_y_se_quita() {
    if !disponible() {
        return eprintln!("sin pdfium.dll: prueba saltada");
    }
    let d = abrir(&pdf("Original", None));
    assert!(d.propios(0).is_empty());
    d.poner_texto(0, None, "Nota", 0.3, 0.5).unwrap();
    let firma = super::firmas::Firma { nombre: "F".into(), trazos: vec![vec![[0.0, 0.2], [0.3, 0.0], [0.6, 0.4], [1.0, 0.1]], vec![[0.5, 0.3]]], alto: 0.4, color: [18, 52, 140], grosor: 0.01, imagen: None };
    d.firmar(0, 0.5, 0.8, 150.0, d.tamanos()[0], &firma).unwrap();
    // Se reconoce despues de guardar y volver a abrir.
    let d = abrir(&d.bytes().unwrap());
    let v = d.propios(0);
    assert_eq!(v.iter().map(|p| p.texto).collect::<Vec<_>>(), vec![true, false]);
    let cerca = |a: f32, b: f32| (a - b).abs() < 0.012;
    let f = v[1].rect;
    assert!(cerca((f[0] + f[2]) / 2.0, 0.5) && cerca((f[1] + f[3]) / 2.0, 0.8) && cerca(f[2] - f[0], 150.0 / 600.0), "{f:?}");
    // Mover el texto y agrandar la firma al doble.
    let t = v[0].rect;
    d.transformar(0, v[0].objeto, t, 0.2, -0.1, 1.0).unwrap();
    d.transformar(0, v[1].objeto, f, 0.0, 0.0, 2.0).unwrap();
    let d = abrir(&d.bytes().unwrap());
    let n = d.propios(0);
    assert!(cerca(n[0].rect[0], t[0] + 0.2) && cerca(n[0].rect[1], t[1] - 0.1), "{t:?} -> {:?}", n[0].rect);
    assert!(cerca(n[1].rect[0], f[0]) && cerca(n[1].rect[2] - n[1].rect[0], 2.0 * (f[2] - f[0])), "{f:?} -> {:?}", n[1].rect);
    // Editar el texto movido lo sigue dejando como agregado.
    d.poner_texto(0, Some(n[0].objeto), "Otra cosa", 0.0, 0.0).unwrap();
    assert_eq!(d.propios(0).len(), 2);
    d.quitar(0, n[1].objeto).unwrap();
    // Lo original no se puede mover ni quitar por aqui.
    assert!(d.quitar(0, 0).is_err());
    let d = abrir(&d.bytes().unwrap());
    assert_eq!(d.propios(0).len(), 1);
    let s = d.texto_pagina(0);
    assert!(s.contains("Original") && s.contains("Otra cosa"), "{s:?}");
}

#[test]
fn la_firma_con_foto_conserva_la_transparencia() {
    if !disponible() {
        return eprintln!("sin pdfium.dll: prueba saltada");
    }
    let d = abrir(&pdf("Fondo", None));
    // Mitad izquierda transparente, mitad derecha azul.
    let (w, h) = (400u32, 200u32);
    let datos = (0..w * h).flat_map(|i| if i % w < w / 2 { [0, 0, 0, 0] } else { [200, 40, 20, 255] }).collect();
    let f = super::firmas::Firma { nombre: "F".into(), trazos: Vec::new(), alto: 0.5, color: [0; 3], grosor: 0.0, imagen: Some(super::firmas::Imagen { w, h, datos }) };
    d.firmar(0, 0.5, 0.5, 200.0, d.tamanos()[0], &f).unwrap();
    let b = d.bytes().unwrap();
    assert!(b.len() < 100_000, "pesa {}", b.len());
    let d = abrir(&b);
    let v = d.propios(0);
    assert_eq!(v.len(), 1);
    assert!(!v[0].texto && (v[0].rect[2] - v[0].rect[0] - 200.0 / 600.0).abs() < 0.005, "{:?}", v[0].rect);
    let p = d.dibujar(0, 600, 800, 0, false).unwrap();
    let en = |x: usize, y: usize| { let i = (y * 600 + x) * 4; [p[i], p[i + 1], p[i + 2]] };
    assert_eq!(en(250, 400), [255, 255, 255]);
    assert!(en(350, 400)[0] > 180 && en(350, 400)[2] < 60, "{:?}", en(350, 400));
    // Se mueve igual que lo demas.
    d.transformar(0, v[0].objeto, v[0].rect, 0.0, 0.2, 1.0).unwrap();
    assert!((d.propios(0)[0].rect[1] - v[0].rect[1] - 0.2).abs() < 0.005);
}

#[test]
fn guardar_un_documento_a_tres_niveles_actualiza_el_de_afuera() {
    if !disponible() {
        return eprintln!("sin pdfium.dll: prueba saltada");
    }
    let dir = std::env::temp_dir().join(format!("vantel-prueba-pdf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (r1, r2, r3) = (dir.join("1.pdf"), dir.join("2.pdf"), dir.join("3.pdf"));
    std::fs::write(&r1, pdf("Uno", Some(&pdf("Dos", Some(&pdf("Tres", None)))))).unwrap();
    let o = Origen::Adjunto(0);
    std::fs::write(&r2, Documento::abrir(&r1, "").unwrap().sacar(o).unwrap().1).unwrap();
    std::fs::write(&r3, Documento::abrir(&r2, "").unwrap().sacar(o).unwrap().1).unwrap();

    let d = Documento::abrir(&r3, "").unwrap();
    let t = d.texto_en(0, 120.0 / 600.0, 93.0 / 800.0).unwrap();
    assert_eq!(t.texto, "Tres");
    d.poner_texto(0, t.objeto, "Cambiado", 0.2, 0.1).unwrap();
    guardar(&d, &r3, &[(r2.clone(), String::new(), o), (r1.clone(), String::new(), o)]).unwrap();

    // Se vuelve a entrar desde el de afuera, como si se abriera de nuevo.
    let a = Documento::abrir(&r1, "").unwrap();
    assert!(a.texto_pagina(0).contains("Uno"));
    let b = abrir(&a.sacar(o).unwrap().1);
    assert!(b.texto_pagina(0).contains("Dos"));
    let c = abrir(&b.sacar(o).unwrap().1);
    assert!(c.texto_pagina(0).contains("Cambiado"), "{:?}", c.texto_pagina(0));
    // Los enlaces siguen funcionando despues de guardar.
    assert_eq!(a.indice()[0].destino, Destino::Camino(vec![Paso::Baja("hijo.pdf".into())]));
    let _ = std::fs::remove_dir_all(&dir);
}

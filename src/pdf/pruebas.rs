//! Pruebas con PDF armados a mano. Usan `vendor/pdfium/pdfium.dll`; solo se saltan si ese archivo no
//! esta (no va en git), nunca porque el motor no haya cargado.

use super::extra::{Destino, Origen};
use super::gotoe::Paso;
use super::motor::{guardar, Historia};
use super::marcas::{self, TipoMarca, Valor};
use super::pdfium::{Documento, ErrorAbrir};

fn disponible() -> bool {
    let hay = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("vendor/pdfium/pdfium.dll").exists();
    assert!(!hay || super::pdfium::disponible(), "pdfium.dll esta pero no cargo");
    hay
}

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

#[test]
fn letras_resaltar_y_comentar() {
    use super::marcas::{self, TipoMarca};
    if !disponible() {
        return eprintln!("sin pdfium.dll: prueba saltada");
    }
    let d = abrir(&pdf("Hola mundo", None));
    let l = d.letras(0);
    assert_eq!(marcas::texto(&l), "Hola mundo");
    // «Hola» parte en x = 100 de 600, con la base en 700 de 800 desde abajo.
    assert!((l[0].r[0] - 100.0 / 600.0).abs() < 0.01 && l[0].r[3] > 0.11 && l[0].r[3] < 0.14, "{:?}", l[0]);
    let (i, encima) = marcas::cerca(&l, l[6].r[0] + 0.005, l[6].r[1] + 0.005, 800.0 / 600.0).unwrap();
    assert!(encima);
    let (a, b) = marcas::palabra(&l, i);
    assert_eq!(marcas::texto(&l[a..b]), "mundo");
    assert_eq!(marcas::linea(&l, i), (0, 10));
    assert!(!marcas::cerca(&l, 0.5, 0.9, 1.33).unwrap().1);
    // Resaltar «mundo» con un comentario, y otra nota suelta.
    let r = marcas::lineas(&l[a..b]);
    assert_eq!(r.len(), 1);
    let blanco = d.dibujar(0, 600, 800, 0, false).unwrap();
    d.marcar(0, TipoMarca::Resaltado, &r, 0xFFD400, "¿Año?").unwrap();
    d.marcar(0, TipoMarca::Nota, &[[0.5, 0.5, 0.5, 0.5]], 0x4AA3FF, "Revisar esto").unwrap();
    let d = abrir(&d.bytes().unwrap());
    let m = d.marcas(0);
    assert_eq!(m.iter().map(|x| (x.tipo, x.nota.as_str(), x.color)).collect::<Vec<_>>(), [(TipoMarca::Resaltado, "¿Año?", 0xFFD400), (TipoMarca::Nota, "Revisar esto", 0x4AA3FF)]);
    assert!(m[0].rects[0].iter().zip(r[0]).all(|(a, b)| (a - b).abs() < 0.003), "{:?} {r:?}", m[0].rects);
    // Se ve: el fondo de «mundo» quedo amarillo y la nota tambien se dibuja.
    let ahora = d.dibujar(0, 600, 800, 0, false).unwrap();
    let px = |b: &[u8], x: f32, y: f32| { let i = ((y * 800.0) as usize * 600 + (x * 600.0) as usize) * 4; (b[i + 2], b[i + 1], b[i]) };
    let p = px(&ahora, r[0][0] + 0.001, r[0][1] + 0.002);
    assert!(p.0 > 200 && p.1 > 150 && p.2 < 120, "{p:?}");
    assert!((0..20).any(|k| px(&ahora, 0.5 + k as f32 / 600.0, 0.51) != px(&blanco, 0.5 + k as f32 / 600.0, 0.51)));
    d.anotar(0, m[1].indice, "Listo").unwrap();
    d.desmarcar(0, m[0].indice).unwrap();
    let m = abrir(&d.bytes().unwrap()).marcas(0);
    assert_eq!(m.iter().map(|x| x.nota.as_str()).collect::<Vec<_>>(), ["Listo"]);
}

#[test]
fn llenar_formularios() {
    use super::marcas::{TipoCampo, Valor};
    if !disponible() {
        return eprintln!("sin pdfium.dll: prueba saltada");
    }
    let d = abrir(&formulario());
    let c = d.campos(0);
    // El de solo lectura no se ofrece.
    assert_eq!(c.iter().map(|x| x.tipo).collect::<Vec<_>>(), [TipoCampo::Texto, TipoCampo::Casilla, TipoCampo::Lista]);
    assert_eq!((c[2].valor.as_str(), c[2].opciones.join(",")), ("Chile", "Chile,Perú,Bolivia".into()));
    assert!((c[0].rect[1] - 80.0 / 800.0).abs() < 0.002 && !c[1].marcado);
    d.llenar(0, c[0].indice, &Valor::Texto("Ñandú Pérez".into())).unwrap();
    d.llenar(0, c[1].indice, &Valor::Alternar).unwrap();
    d.llenar(0, c[2].indice, &Valor::Indice(1)).unwrap();
    let d = abrir(&d.bytes().unwrap());
    let c = d.campos(0);
    assert_eq!((c[0].valor.as_str(), c[1].marcado, c[2].valor.as_str()), ("Ñandú Pérez", true, "Perú"));
    // Lo escrito se ve en la pagina, no solo en los datos.
    let px = d.dibujar(0, 600, 800, 0, false).unwrap();
    let oscuros = |x0: usize, y0: usize, x1: usize, y1: usize| (y0..y1).flat_map(|y| (x0..x1).map(move |x| (y * 600 + x) * 4)).filter(|i| px[*i] < 100).count();
    assert!(oscuros(100, 80, 200, 100) > 40 && oscuros(100, 180, 120, 200) > 200, "{} {}", oscuros(100, 80, 200, 100), oscuros(100, 180, 120, 200));
    d.llenar(0, c[1].indice, &Valor::Alternar).unwrap();
    assert!(!d.campos(0)[1].marcado);
}

#[test]
fn cambiar_el_orden_de_las_paginas() {
    if !disponible() {
        return eprintln!("sin pdfium.dll: prueba saltada");
    }
    let dir = std::env::temp_dir().join(format!("vantel-orden-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    abrir(&pdf("Uno", None)).exportar(None, Some(&abrir(&pdf("Dos", None))), &dir.join("2.pdf")).unwrap();
    Documento::abrir(&dir.join("2.pdf"), "").unwrap().exportar(None, Some(&abrir(&pdf("Tres", None))), &dir.join("3.pdf")).unwrap();
    let d = Documento::abrir(&dir.join("3.pdf"), "").unwrap();
    d.mover_pagina(0, 2).unwrap();
    let d = abrir(&d.bytes().unwrap());
    assert_eq!((0..3).map(|i| d.texto_pagina(i).trim().to_string()).collect::<Vec<_>>(), ["Dos", "Tres", "Uno"]);
    let _ = std::fs::remove_dir_all(dir);
}

/// Un formulario con un texto, una casilla, una lista y un campo de solo lectura.
pub fn formulario() -> Vec<u8> {
    let s = |t: &str| t.as_bytes().to_vec();
    let ap = |t: &str| flujo("/Type/XObject/Subtype/Form/BBox[0 0 20 20]", t.as_bytes());
    armar(&[
        s("<</Type/Catalog/Pages 2 0 R/AcroForm<</Fields[5 0 R 6 0 R 7 0 R 10 0 R]/DR<</Font<</Helv 4 0 R>>>>/DA(/Helv 12 Tf 0 g)>>>>"),
        s("<</Type/Pages/Kids[3 0 R]/Count 1>>"),
        s("<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Annots[5 0 R 6 0 R 7 0 R 10 0 R]>>"),
        s("<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>"),
        s("<</Type/Annot/Subtype/Widget/FT/Tx/T(nombre)/F 4/Rect[100 700 300 720]/DA(/Helv 12 Tf 0 g)/P 3 0 R>>"),
        s("<</Type/Annot/Subtype/Widget/FT/Btn/T(acepto)/F 4/Rect[100 600 120 620]/V/Off/AS/Off/AP<</N<</Yes 8 0 R/Off 9 0 R>>>>/P 3 0 R>>"),
        s("<</Type/Annot/Subtype/Widget/FT/Ch/Ff 131072/T(pais)/F 4/Rect[100 500 300 520]/DA(/Helv 12 Tf 0 g)/Opt[(Chile)(Per\\372)(Bolivia)]/V(Chile)/P 3 0 R>>"),
        ap("0 0 20 20 re f"),
        ap(""),
        s("<</Type/Annot/Subtype/Widget/FT/Tx/Ff 1/T(fijo)/V(no tocar)/F 4/Rect[100 400 300 420]/DA(/Helv 12 Tf 0 g)/P 3 0 R>>"),
    ])
}

/// Un PDF con una pagina por texto.
pub fn de_varias(textos: &[&str]) -> Vec<u8> {
    let s = |t: &str| t.as_bytes().to_vec();
    let kids: Vec<String> = (0..textos.len()).map(|i| format!("{} 0 R", 4 + i * 2)).collect();
    let mut o = vec![s("<</Type/Catalog/Pages 2 0 R>>"), s(&format!("<</Type/Pages/Kids[{}]/Count {}>>", kids.join(" "), textos.len())), s("<</Type/Font/Subtype/Type1/BaseFont/Helvetica/Encoding/WinAnsiEncoding>>")];
    for (i, t) in textos.iter().enumerate() {
        o.push(s(&format!("<</Type/Page/Parent 2 0 R/MediaBox[0 0 600 800]/Resources<</Font<</F1 3 0 R>>>>/Contents {} 0 R>>", 5 + i * 2)));
        o.push(flujo("", format!("BT /F1 24 Tf 60 700 Td ({t}) Tj 0 -40 Td /F1 12 Tf (Una linea mas chica debajo, para leer.) Tj ET").as_bytes()));
    }
    armar(&o)
}

#[test]
fn copia_con_contrasena() {
    if !disponible() {
        return;
    }
    let d = abrir(&formulario());
    d.llenar(0, d.campos(0)[0].indice, &Valor::Texto("Ana (la de «Soto»)".into())).unwrap();
    let b = super::cifrar::proteger(&d.bytes().unwrap(), "clave ñandú").unwrap();
    assert!(matches!(Documento::de_bytes(b.clone(), ""), Err(ErrorAbrir::Clave)));
    assert!(matches!(Documento::de_bytes(b.clone(), "otra"), Err(ErrorAbrir::Clave)));
    // Los textos y los flujos vuelven iguales.
    let c = Documento::de_bytes(b, "clave ñandú").map_err(|e| format!("{e:?}")).unwrap();
    assert_eq!(c.campos(0), d.campos(0));
    assert_eq!(c.dibujar(0, 300, 400, 0, false), d.dibujar(0, 300, 400, 0, false));
    // Y uno con flujos comprimidos, documentos adentro e indice.
    let d = abrir(&pdf("Afuera", Some(&pdf("Adentro", None))));
    let c = Documento::de_bytes(super::cifrar::proteger(&d.bytes().unwrap(), "x").unwrap(), "x").map_err(|e| format!("{e:?}")).unwrap();
    assert_eq!((c.texto_pagina(0), c.adjuntos()), (d.texto_pagina(0), d.adjuntos()));
    assert!(super::cifrar::proteger(&d.bytes().unwrap(), "").is_err());
}

#[test]
fn tapar_borra_de_verdad() {
    if !disponible() {
        return;
    }
    let d = abrir(&de_varias(&["Secreto 12345", "Otra"]));
    let t = d.tamanos()[0];
    let l = d.letras(0);
    let r = marcas::lineas(&l[8..13]);
    d.marcar(0, TipoMarca::Resaltado, &r, 0xFFFF00, "nota 12345").unwrap();
    d.tapar(0, t, &r).unwrap();
    let b = d.bytes().unwrap();
    // Ni en la pagina ni suelto en alguna parte del archivo.
    if let Some(p) = b.windows(5).position(|w| w == b"12345") {
        panic!("quedo el texto en el archivo: {}", String::from_utf8_lossy(&b[p.saturating_sub(400)..p + 60]));
    }
    let d = abrir(&b);
    assert!(d.letras(0).is_empty() && d.marcas(0).is_empty());
    assert!(d.texto_pagina(1).contains("Otra"));
    // Donde estaba quedo negro, y el resto se sigue viendo.
    let px = d.dibujar(0, 600, 800, 0, false).unwrap();
    let en = |u: f32, v: f32| px[((v * 800.0) as usize * 600 + (u * 600.0) as usize) * 4];
    let q = r[0];
    assert!(en((q[0] + q[2]) / 2.0, (q[1] + q[3]) / 2.0) < 10);
    assert!(en(0.95, 0.95) > 245);
    let palabra = &l[0..7];
    let oscuros = (0..200).filter(|i| en(palabra[0].r[0] + (palabra[6].r[2] - palabra[0].r[0]) * *i as f32 / 200.0, (q[1] + q[3]) / 2.0) < 128).count();
    assert!(oscuros > 5, "la palabra de al lado desaparecio");
}

#[test]
fn marca_de_agua_y_comic() {
    if !disponible() {
        return;
    }
    let d = abrir(&de_varias(&["Uno", "Dos"]));
    let antes = d.dibujar(1, 300, 400, 0, false).unwrap();
    d.marca_agua("BORRADOR").unwrap();
    let ahora = d.dibujar(1, 300, 400, 0, false).unwrap();
    // Pasa por el centro y el texto de abajo sigue ahi.
    let gris = |px: &[u8]| (120..280).flat_map(|y| (60..240).map(move |x| (x, y))).filter(|(x, y)| px[(y * 300 + x) * 4] < 240).count();
    assert!(gris(&antes) == 0 && gris(&ahora) > 1500, "{} {}", gris(&antes), gris(&ahora));
    assert!(d.texto_pagina(1).contains("Dos"));

    let r = std::env::temp_dir().join(format!("vantel-comic-{}.cbz", std::process::id()));
    let foto = |w: u32, h: u32, v: u8| crate::convertir::imagen::Imagen { w, h, px: vec![v; (w * h * 4) as usize] };
    {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(&r).unwrap());
        let o = zip::write::SimpleFileOptions::default();
        for (n, i) in [("p10.jpg", foto(300, 200, 255)), ("p2.png", foto(100, 200, 255)), ("leeme.txt", foto(1, 1, 0))] {
            z.start_file(n, o).unwrap();
            let f = if n.ends_with("png") { crate::convertir::imagen::Formato::Png } else { crate::convertir::imagen::Formato::Jpeg };
            z.write_all(&crate::convertir::imagen::codificar(&i, f, 90).unwrap()).unwrap();
        }
        z.finish().unwrap();
    }
    let d = Documento::abrir(&r, "").map_err(|e| format!("{e:?}")).unwrap();
    let _ = std::fs::remove_file(&r);
    // En orden natural: la 2 (alta) antes que la 10 (acostada).
    let t = d.tamanos();
    assert!(t.len() == 2 && t[0].h > t[0].w && t[1].w > t[1].h, "{:?}", t.iter().map(|t| (t.w, t.h)).collect::<Vec<_>>());
}

#[test]
fn firmas_digitales_se_comprueban() {
    if !disponible() {
        return;
    }
    let b = include_bytes!("muestras/firmado.pdf").to_vec();
    let f = abrir(&b).firmas_digitales(&b);
    // Firmada por un certificado propio: lo firmado esta intacto, pero nadie responde por el.
    assert_eq!((f.len(), f[0].quien.as_str(), f[0].intacta, f[0].confiable, f[0].agregado), (1, "Prueba de Vantel", true, false, false));
    let mut c = b.clone();
    let p = c.windows(8).position(|w| w == b"MediaBox").unwrap();
    c[p + 9] = b'1';
    assert!(!abrir(&b).firmas_digitales(&c)[0].intacta);
    let mut c = b.clone();
    c.extend(b"5 0 obj<<>>endobj");
    let f = abrir(&b).firmas_digitales(&c);
    assert!(f[0].intacta && f[0].agregado);
}

#[test]
fn lo_que_dice_la_voz() {
    let l: Vec<marcas::Letra> = "ca\u{FFFE}\nsa y\nsol".chars().map(|c| marcas::Letra { c, r: [0.0; 4] }).collect();
    let (t, m) = super::voz::hablado(&l, 100);
    assert_eq!(String::from_utf16_lossy(&t), "casa y sol");
    assert_eq!(m.len(), t.len());
    assert_eq!((m[2], m[7]), (104, 109));
}

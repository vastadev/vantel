//! Lo que cambia paginas enteras: tapar datos, marca de agua, comics hechos PDF; y comprobar firmas.

use std::ffi::c_void;
use std::path::Path;

use windows::core::PCSTR;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::GetProcAddress;

use super::extra::de_norma;
use super::pdfium::{usar, Doc, Documento, Lib, Pagina, Tam};
use crate::i18n::tr;

type P = *mut c_void;

/// Una funcion de la DLL que solo se usa aqui.
unsafe fn buscar(l: &Lib, n: &'static str) -> Option<unsafe extern "system" fn() -> isize> {
    debug_assert!(n.ends_with('\0'));
    let dll: HMODULE = l.dll();
    GetProcAddress(dll, PCSTR(n.as_ptr()))
}

/// Lo que dice una firma digital del documento.
#[derive(Clone, PartialEq, Debug)]
pub struct FirmaDigital {
    pub quien: String,
    /// Lo firmado no cambio.
    pub intacta: bool,
    /// Windows confia en quien emitio el certificado.
    pub confiable: bool,
    /// Despues de firmar se agrego algo al archivo.
    pub agregado: bool,
}

impl Documento {
    /// Tapa zonas de una pagina **de verdad**: la pagina pasa a ser una foto con los rectangulos negros
    /// encima, y se va todo lo que tenia debajo (texto, imagenes, comentarios y campos).
    pub fn tapar(&self, pag: i32, tam: Tam, rects: &[[f32; 4]]) -> Result<(), String> {
        // 200 puntos por pulgada: se lee y se imprime bien.
        let k = (200.0 / 72.0f32).min(5000.0 / tam.w.max(tam.h));
        let (w, h) = ((tam.w * k) as i32, (tam.h * k) as i32);
        let mut px = self.dibujar(pag, w, h, 0, false).ok_or(tr("No se pudo dibujar la página"))?;
        for r in rects {
            let en = |v: f32, m: i32| ((v * m as f32) as i32).clamp(0, m);
            let (x0, x1) = (en(r[0], w).saturating_sub(1).max(0), (en(r[2], w) + 1).min(w));
            for y in (en(r[1], h) - 1).max(0)..(en(r[3], h) + 1).min(h) {
                px[((y * w + x0) * 4) as usize..((y * w + x1) * 4) as usize].chunks_exact_mut(4).for_each(|p| p.copy_from_slice(&[0, 0, 0, 255]));
            }
        }
        let ok = usar(|l| unsafe {
            let x = l.extra.as_ref()?;
            let quitar_nota: unsafe extern "C" fn(Pagina, i32) -> i32 = std::mem::transmute(buscar(l, "FPDFPage_RemoveAnnot\0")?);
            let mut p = (l.LoadPage)(self.doc, pag);
            if p.is_null() {
                return None;
            }
            let o = (x.NewImage)(self.doc);
            // Formato 3: BGRx, sin transparencia.
            let b = (x.BitmapCreateEx)(w, h, 3, px.as_mut_ptr() as P, w * 4);
            let ok = !o.is_null() && !b.is_null() && (x.ImageSetBitmap)(&mut p, 1, o, b) != 0;
            if !b.is_null() {
                (l.BitmapDestroy)(b);
            }
            if !ok {
                (l.ClosePage)(p);
                return None;
            }
            let (a, d, c) = (de_norma(x, p, 0.0, 1.0), de_norma(x, p, 1.0, 1.0), de_norma(x, p, 0.0, 0.0));
            for i in (0..(x.CountObjects)(p)).rev() {
                let v = (x.GetObject)(p, i);
                if !v.is_null() && (x.RemoveObject)(p, v) != 0 {
                    (x.ObjDestroy)(v);
                }
            }
            for i in (0..(x.AnnotCount)(p)).rev() {
                quitar_nota(p, i);
            }
            (x.ObjSetMatrix)(o, &[d.0 - a.0, d.1 - a.1, c.0 - a.0, c.1 - a.1, a.0, a.1]);
            (x.InsertObject)(p, o);
            // Si algo se resistio, no se da por tapado.
            let ok = (x.CountObjects)(p) == 1 && (x.AnnotCount)(p) == 0 && (x.GenerateContent)(p) != 0;
            (l.ClosePage)(p);
            ok.then_some(())
        });
        // Desde aqui, cada vez que se escriba se descarta lo que ya nadie usa.
        self.barrer.set(true);
        ok.flatten().ok_or_else(|| tr("No se pudo tapar esta página").to_string())
    }

    /// Un texto grande, gris y en diagonal en todas las paginas.
    pub fn marca_agua(&self, texto: &str) -> Result<(), String> {
        let t16: Vec<u16> = texto.encode_utf16().chain(Some(0)).collect();
        let ok = usar(|l| unsafe {
            let x = l.extra.as_ref()?;
            for i in 0..(l.GetPageCount)(self.doc) {
                let p = (l.LoadPage)(self.doc, i);
                if p.is_null() {
                    return None;
                }
                let o = (x.NewText)(self.doc, c"Helvetica-Bold".as_ptr() as *const i8, 72.0);
                if o.is_null() || (x.SetText)(o, t16.as_ptr()) == 0 {
                    (l.ClosePage)(p);
                    return None;
                }
                let (mut a, mut b, mut c, mut d) = (0.0, 0.0, 0.0, 0.0);
                (x.ObjBounds)(o, &mut a, &mut b, &mut c, &mut d);
                let (tw, th) = ((c - a).max(1.0), d - b);
                // Los ejes de la pagina como se ve (puede venir girada).
                let (o0, ex, ey) = (de_norma(x, p, 0.0, 1.0), de_norma(x, p, 1.0, 1.0), de_norma(x, p, 0.0, 0.0));
                let (vx, vy) = ((ex.0 - o0.0, ex.1 - o0.1), (ey.0 - o0.0, ey.1 - o0.1));
                let (pw, ph) = (vx.0.hypot(vx.1).max(1.0), vy.0.hypot(vy.1).max(1.0));
                let (ux, uy) = ((vx.0 / pw, vx.1 / pw), (vy.0 / ph, vy.1 / ph));
                let ang = ph.atan2(pw);
                let k = (pw.hypot(ph) * 0.62 / tw).min(pw.min(ph) * 0.30 / 72.0 * 1.4);
                let (cs, sn) = (ang.cos() * k, ang.sin() * k);
                let (dx, dy) = ((ux.0 * cs + uy.0 * sn, ux.1 * cs + uy.1 * sn), (uy.0 * cs - ux.0 * sn, uy.1 * cs - ux.1 * sn));
                let (mx, my) = (a + tw / 2.0, b + th / 2.0);
                let centro = (o0.0 + (vx.0 + vy.0) / 2.0, o0.1 + (vx.1 + vy.1) / 2.0);
                (x.ObjSetMatrix)(o, &[dx.0, dx.1, dy.0, dy.1, centro.0 - dx.0 * mx - dy.0 * my, centro.1 - dx.1 * mx - dy.1 * my]);
                (x.ObjSetFill)(o, 120, 120, 120, 70);
                (x.InsertObject)(p, o);
                let ok = (x.GenerateContent)(p) != 0;
                (l.ClosePage)(p);
                if !ok {
                    return None;
                }
            }
            Some(())
        });
        ok.flatten().ok_or_else(|| tr("No se pudo poner la marca de agua").to_string())
    }

    /// Las firmas digitales, comprobadas con Windows. `bytes`: el archivo tal como esta en el disco.
    pub fn firmas_digitales(&self, bytes: &[u8]) -> Vec<FirmaDigital> {
        type Leer = unsafe extern "C" fn(P, P, u32) -> u32;
        let crudas: Vec<(Vec<u8>, Vec<i32>)> = usar(|l| unsafe {
            let x = l.extra.as_ref()?;
            let objeto: unsafe extern "C" fn(Doc, i32) -> P = std::mem::transmute(buscar(l, "FPDF_GetSignatureObject\0")?);
            let contenido: Leer = std::mem::transmute(buscar(l, "FPDFSignatureObj_GetContents\0")?);
            let rango: Leer = std::mem::transmute(buscar(l, "FPDFSignatureObj_GetByteRange\0")?);
            Some(
                (0..(x.Signatures)(self.doc))
                    .filter_map(|i| {
                        let o = objeto(self.doc, i);
                        let mut c = vec![0u8; contenido(o, std::ptr::null_mut(), 0) as usize];
                        contenido(o, c.as_mut_ptr() as P, c.len() as u32);
                        let mut r = vec![0i32; rango(o, std::ptr::null_mut(), 0) as usize];
                        rango(o, r.as_mut_ptr() as P, r.len() as u32);
                        (!c.is_empty()).then_some((c, r))
                    })
                    .collect(),
            )
        })
        .flatten()
        .unwrap_or_default();
        crudas.into_iter().map(|(c, r)| comprobar(bytes, &c, &r)).collect()
    }
}

fn comprobar(bytes: &[u8], firma: &[u8], rango: &[i32]) -> FirmaDigital {
    use windows::Win32::Security::Cryptography::*;
    let mut f = FirmaDigital { quien: String::new(), intacta: false, confiable: false, agregado: false };
    let partes: Option<Vec<&[u8]>> = rango.chunks_exact(2).map(|p| bytes.get(usize::try_from(p[0]).ok()?..usize::try_from(p[0]).ok()?.checked_add(usize::try_from(p[1]).ok()?)?)).collect();
    let Some(partes) = partes.filter(|p| !p.is_empty()) else { return f };
    let fin = rango.chunks_exact(2).map(|p| p[0] as i64 + p[1] as i64).max().unwrap_or(0) as usize;
    f.agregado = bytes.get(fin..).is_some_and(|r| r.iter().any(|b| !b.is_ascii_whitespace()));
    // El hueco de la firma viene relleno con ceros: el tamano real lo dice su encabezado.
    let largo = match firma {
        [0x30, n, ..] if *n < 0x80 => 2 + *n as usize,
        [0x30, n, r @ ..] if (*n & 0x7F) as usize <= 4 && r.len() >= (*n & 0x7F) as usize => 2 + (*n & 0x7F) as usize + r[..(*n & 0x7F) as usize].iter().fold(0usize, |a, b| a << 8 | *b as usize),
        _ => firma.len(),
    };
    let firma = &firma[..largo.min(firma.len())];
    unsafe {
        let para = CRYPT_VERIFY_MESSAGE_PARA { cbSize: std::mem::size_of::<CRYPT_VERIFY_MESSAGE_PARA>() as u32, dwMsgAndCertEncodingType: X509_ASN_ENCODING.0 | PKCS_7_ASN_ENCODING.0, ..Default::default() };
        let punteros: Vec<*const u8> = partes.iter().map(|p| p.as_ptr()).collect();
        let largos: Vec<u32> = partes.iter().map(|p| p.len() as u32).collect();
        let mut cert: *mut CERT_CONTEXT = std::ptr::null_mut();
        f.intacta = CryptVerifyDetachedMessageSignature(&para, 0, firma, partes.len() as u32, punteros.as_ptr(), largos.as_ptr(), Some(&mut cert)).is_ok();
        if cert.is_null() {
            return f;
        }
        let mut n = [0u16; 256];
        let k = CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, None, Some(&mut n));
        f.quien = String::from_utf16_lossy(&n[..(k as usize).saturating_sub(1)]);
        let mut cadena: *mut CERT_CHAIN_CONTEXT = std::ptr::null_mut();
        let pide = CERT_CHAIN_PARA { cbSize: std::mem::size_of::<CERT_CHAIN_PARA>() as u32, ..Default::default() };
        // Solo con lo que ya esta en el equipo: comprobar una firma no avisa a nadie por internet.
        if CertGetCertificateChain(None, cert, None, None, &pide, CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL, None, &mut cadena).is_ok() && !cadena.is_null() {
            f.confiable = (*cadena).TrustStatus.dwErrorStatus == 0;
            CertFreeCertificateChain(cadena);
        }
        let _ = CertFreeCertificateContext(Some(cert));
    }
    f
}

/// Es un comic en zip (.cbz).
pub fn es_comic(r: &Path) -> bool {
    r.extension().is_some_and(|e| e.eq_ignore_ascii_case("cbz"))
}

/// Un comic (.cbz) como PDF: una pagina por foto, en el orden de sus nombres.
pub fn comic(ruta: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let f = std::fs::File::open(ruta).map_err(|e| e.to_string())?;
    let mut z = zip::ZipArchive::new(std::io::BufReader::new(f)).map_err(|e| e.to_string())?;
    let mut fotos: Vec<(String, usize)> = (0..z.len())
        .filter_map(|i| {
            let e = z.by_index(i).ok()?;
            let n = e.name().to_string();
            let ext = n.rsplit('.').next()?.to_lowercase();
            (e.is_file() && !n.contains("__MACOSX") && ["jpg", "jpeg", "png", "webp", "gif", "bmp", "avif"].contains(&ext.as_str())).then_some((n, i))
        })
        .collect();
    if fotos.is_empty() {
        return Err(tr("Este cómic no trae imágenes").into());
    }
    fotos.sort_by(|a, b| crate::explorador::datos::natural(&a.0, &b.0));
    let mut paginas = Vec::new();
    let mut peso = 0;
    for (n, i) in fotos {
        let mut d = Vec::new();
        // Un zip puede mentir con su tamano: se corta en algo razonable.
        z.by_index(i).map_err(|e| e.to_string())?.take(80 << 20).read_to_end(&mut d).map_err(|e| e.to_string())?;
        peso += d.len();
        if peso > 1500 << 20 {
            return Err(tr("Este cómic es demasiado grande").into());
        }
        let jpeg = d.starts_with(&[0xFF, 0xD8]);
        let (w, h, d) = match (jpeg, crate::convertir::imagen::medidas_jpeg(&d)) {
            (true, Some((w, h))) => (w, h, d),
            _ => {
                let img = crate::convertir::imagen::de_memoria(&d).ok_or_else(|| crate::i18n::fmt("No se pudo abrir «{}»", &[&n]))?;
                (img.w, img.h, crate::convertir::imagen::codificar(&img, crate::convertir::imagen::Formato::Jpeg, 90).map_err(|e| format!("{n}: {e}"))?)
            }
        };
        paginas.push((w, h, d));
    }
    Ok(crate::convertir::imagen::pdf_de_jpegs(&paginas))
}

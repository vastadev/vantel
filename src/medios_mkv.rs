//! Leer un MKV o un MP4 sin sus pistas de sonido Dolby (AC-3, E-AC-3, TrueHD) y DTS.
//!
//! Windows 11 dejo de traer el decodificador de Dolby y nunca trajo el de DTS. Con una de esas pistas, el
//! motor multimedia rechaza el archivo entero, aunque la imagen la sepa leer. Aqui se le entrega el mismo
//! archivo con esas pistas marcadas como relleno: la descripcion de una pista (`TrackEntry`, 0xAE) y el
//! relleno (`Void`, 0xEC) se marcan con un solo byte, asi que basta cambiar ese al leer. En un MP4 es lo
//! mismo con cuatro letras: `trak` pasa a `free`. El archivo del disco no se toca.

use std::collections::HashMap;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Mutex;

use windows::core::{implement, IUnknown, Interface, Result};
use windows::Win32::Foundation::{BOOL, E_FAIL, E_NOTIMPL};
use windows::Win32::Media::MediaFoundation::*;

use crate::video::subtitulos::Ebml;

const RELLENO: u8 = 0xEC;

/// El archivo sin esas pistas, listo para el motor. None si no trae ninguna.
pub fn sin_dolby(ruta: &Path) -> Option<IMFByteStream> {
    let f = std::fs::File::open(ruta).ok()?;
    let largo = f.metadata().ok()?.len();
    let mut f = BufReader::new(f);
    let mut marcas: Vec<(u64, u8)> = pistas_mkv(&mut f, largo).unwrap_or_default().into_iter().map(|p| (p, RELLENO)).collect();
    if marcas.is_empty() {
        f.seek(SeekFrom::Start(0)).ok()?;
        marcas = pistas_mp4(&mut f, largo).unwrap_or_default().into_iter().flat_map(|p| (0..4).map(move |i| (p + i, b"free"[i as usize]))).collect();
    }
    if marcas.is_empty() {
        return None;
    }
    let f = std::fs::File::open(ruta).ok()?;
    Some(Corriente { a: Mutex::new(Abierto { f, pos: 0 }), largo, marcas, leidos: Mutex::new(HashMap::new()) }.into())
}

/// En un MP4, donde esta la palabra `trak` de cada pista de sonido que Windows no sabe leer.
fn pistas_mp4<R: Read + Seek>(mut r: R, total: u64) -> Option<Vec<u64>> {
    let mut pos = 0;
    while pos + 8 <= total {
        r.seek(SeekFrom::Start(pos)).ok()?;
        let mut c = [0u8; 16];
        r.read_exact(&mut c[..8]).ok()?;
        let (mut largo, mut cab) = (u32::from_be_bytes(c[..4].try_into().ok()?) as u64, 8);
        if largo == 1 {
            r.read_exact(&mut c[8..]).ok()?;
            (largo, cab) = (u64::from_be_bytes(c[8..].try_into().ok()?), 16);
        }
        if &c[4..8] == b"moov" {
            let mut b = vec![0u8; usize::try_from(largo.checked_sub(cab)?).ok().filter(|n| *n < 256 << 20)?];
            r.read_exact(&mut b).ok()?;
            return Some(trak_dolby(&b).into_iter().map(|p| pos + cab + p as u64).collect());
        }
        // 0: llega hasta el final.
        if largo < cab {
            return None;
        }
        pos = pos.checked_add(largo)?;
    }
    None
}

fn trak_dolby(moov: &[u8]) -> Vec<usize> {
    let (mut v, mut i) = (Vec::new(), 0);
    while i + 8 <= moov.len() {
        let n = u32::from_be_bytes([moov[i], moov[i + 1], moov[i + 2], moov[i + 3]]) as usize;
        if n < 8 || i + n > moov.len() {
            break;
        }
        let a = &moov[i..i + n];
        // stsd: version (4), cuantos (4), y el primero: largo (4) y formato (4).
        let formato = a.windows(4).position(|x| x == b"stsd").and_then(|p| a.get(p + 16..p + 20));
        if &a[4..8] == b"trak" && formato.is_some_and(|f| [b"ac-3", b"ec-3", b"mlpa", b"dtsc", b"dtse", b"dtsh", b"dtsl", b"dtsx"].iter().any(|x| f == *x)) {
            v.push(i + 4);
        }
        i += n;
    }
    v
}

/// Donde empieza cada pista de sonido de un MKV que Windows no sabe leer.
fn pistas_mkv<R: Read + Seek>(r: R, total: u64) -> Option<Vec<u64>> {
    let mut e = Ebml { r, pos: 0 };
    let mut v = Vec::new();
    let mut pista = 0;
    while e.pos < total {
        let aqui = e.pos;
        let id = e.numero(true)?;
        let largo = e.numero(false)?;
        let fin = e.pos.saturating_add(largo);
        match id {
            0x1A45DFA3 if aqui == 0 => {}
            _ if aqui == 0 => return None,
            // Segment y Tracks: se entra.
            0x18538067 | 0x1654AE6B => continue,
            0xAE => {
                pista = aqui;
                continue;
            }
            0x86 => {
                let c = String::from_utf8_lossy(&e.datos(largo)?).to_uppercase();
                if ["A_AC3", "A_EAC3", "A_TRUEHD", "A_MLP", "A_DTS"].iter().any(|x| c.starts_with(x)) {
                    v.push(pista);
                }
            }
            // Las pistas van antes de la imagen.
            0x1F43B675 => break,
            _ => {}
        }
        e.ir(fin.min(total))?;
    }
    Some(v)
}

struct Abierto {
    f: std::fs::File,
    pos: u64,
}

#[implement(IMFByteStream)]
struct Corriente {
    a: Mutex<Abierto>,
    largo: u64,
    /// Los bytes que se cambian al leer: (lugar, valor).
    marcas: Vec<(u64, u8)>,
    /// Lo que leyo cada pedido que aun no se retira.
    leidos: Mutex<HashMap<usize, u32>>,
}

impl Corriente {
    /// Lee desde donde esta, con las pistas tapadas.
    fn leer(&self, b: &mut [u8]) -> Result<u32> {
        let mut a = self.a.lock().unwrap_or_else(|e| e.into_inner());
        let desde = a.pos;
        a.f.seek(SeekFrom::Start(desde))?;
        let mut n = 0;
        while n < b.len() {
            match a.f.read(&mut b[n..])? {
                0 => break,
                k => n += k,
            }
        }
        a.pos += n as u64;
        for (p, por) in &self.marcas {
            if let Some(x) = p.checked_sub(desde).and_then(|i| b[..n].get_mut(i as usize)) {
                *x = *por;
            }
        }
        Ok(n as u32)
    }
}

impl IMFByteStream_Impl for Corriente_Impl {
    fn GetCapabilities(&self) -> Result<u32> {
        Ok(MFBYTESTREAM_IS_READABLE | MFBYTESTREAM_IS_SEEKABLE)
    }
    fn GetLength(&self) -> Result<u64> {
        Ok(self.largo)
    }
    fn SetLength(&self, _: u64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn GetCurrentPosition(&self) -> Result<u64> {
        Ok(self.a.lock().unwrap_or_else(|e| e.into_inner()).pos)
    }
    fn SetCurrentPosition(&self, p: u64) -> Result<()> {
        self.a.lock().unwrap_or_else(|e| e.into_inner()).pos = p.min(self.largo);
        Ok(())
    }
    fn IsEndOfStream(&self) -> Result<BOOL> {
        Ok(BOOL::from(self.GetCurrentPosition()? >= self.largo))
    }
    fn Read(&self, pb: *mut u8, cb: u32, leidos: *mut u32) -> Result<()> {
        if pb.is_null() {
            return Err(E_FAIL.into());
        }
        let n = self.leer(unsafe { std::slice::from_raw_parts_mut(pb, cb as usize) })?;
        if !leidos.is_null() {
            unsafe { *leidos = n };
        }
        Ok(())
    }
    /// Son lecturas del disco y Windows ya las pide desde otro hilo: se hacen de una vez y se avisa.
    fn BeginRead(&self, pb: *mut u8, cb: u32, aviso: Option<&IMFAsyncCallback>, estado: Option<&IUnknown>) -> Result<()> {
        let mut n = 0;
        self.Read(pb, cb, &mut n)?;
        unsafe {
            let r = MFCreateAsyncResult(None, aviso, estado)?;
            self.leidos.lock().unwrap_or_else(|e| e.into_inner()).insert(r.as_raw() as usize, n);
            MFInvokeCallback(&r)
        }
    }
    fn EndRead(&self, r: Option<&IMFAsyncResult>) -> Result<u32> {
        r.and_then(|r| self.leidos.lock().unwrap_or_else(|e| e.into_inner()).remove(&(r.as_raw() as usize))).ok_or(E_FAIL.into())
    }
    fn Write(&self, _: *const u8, _: u32) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn BeginWrite(&self, _: *const u8, _: u32, _: Option<&IMFAsyncCallback>, _: Option<&IUnknown>) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
    fn EndWrite(&self, _: Option<&IMFAsyncResult>) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }
    fn Seek(&self, desde: MFBYTESTREAM_SEEK_ORIGIN, cuanto: i64, _: u32) -> Result<u64> {
        let base = if desde == msoCurrent { self.GetCurrentPosition()? as i64 } else { 0 };
        self.SetCurrentPosition(base.saturating_add(cuanto).max(0) as u64)?;
        self.GetCurrentPosition()
    }
    fn Flush(&self) -> Result<()> {
        Ok(())
    }
    fn Close(&self) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn el(id: u32, d: &[u8]) -> Vec<u8> {
        let mut v: Vec<u8> = id.to_be_bytes().into_iter().skip_while(|x| *x == 0).collect();
        v.extend((d.len() as u64 | 1 << 56).to_be_bytes());
        v.extend(d);
        v
    }

    #[test]
    fn encuentra_y_tapa_solo_las_que_no_se_leen() {
        let pista = |n: u8, c: &str| el(0xAE, &[el(0xD7, &[n]), el(0x86, c.as_bytes())].concat());
        let pistas = el(0x1654AE6B, &[pista(1, "V_MPEG4/ISO/AVC"), pista(2, "A_AC3"), pista(3, "A_AAC"), pista(4, "A_DTS")].concat());
        let b = [el(0x1A45DFA3, &[1, 2, 3]), el(0x18538067, &[pistas, el(0x1F43B675, &[0; 50])].concat())].concat();
        let m = pistas_mkv(std::io::Cursor::new(&b), b.len() as u64).unwrap();
        assert_eq!(m.len(), 2);
        assert!(m.iter().all(|p| b[*p as usize] == 0xAE));
        // Lo que no es un MKV no se toca.
        assert!(pistas_mkv(std::io::Cursor::new(b"RIFFxxxxAVI "), 12).is_none());
        // Leido de a pedazos que parten en cualquier lado, sale igual salvo esos dos bytes.
        let ruta = std::env::temp_dir().join(format!("vantel-mkv-{}.mkv", std::process::id()));
        std::fs::write(&ruta, &b).unwrap();
        let s = sin_dolby(&ruta).unwrap();
        let mut leido: Vec<u8> = Vec::new();
        loop {
            let (mut p, mut n) = ([0u8; 7], 0);
            unsafe { s.Read(&mut p, &mut n) }.unwrap();
            if n == 0 {
                break;
            }
            leido.extend(&p[..n as usize]);
        }
        let mut esperado = b.clone();
        m.iter().for_each(|p| esperado[*p as usize] = RELLENO);
        assert_eq!(leido, esperado);
        drop(s);
        let _ = std::fs::remove_file(ruta);
    }

    #[test]
    fn en_un_mp4() {
        let at = |t: &[u8], d: &[u8]| [&(d.len() as u32 + 8).to_be_bytes()[..], t, d].concat();
        let trak = |f: &[u8]| at(b"trak", &at(b"stsd", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], &at(f, &[0; 20])].concat()));
        let b = [at(b"ftyp", b"isom"), at(b"moov", &[at(b"mvhd", &[0; 12]), trak(b"avc1"), trak(b"ac-3"), trak(b"mp4a")].concat())].concat();
        let m = pistas_mp4(std::io::Cursor::new(&b), b.len() as u64).unwrap();
        assert_eq!(m.len(), 1);
        assert_eq!(&b[m[0] as usize..][..4], b"trak");
        let p = b.windows(4).position(|x| x == b"ac-3").unwrap() as u64;
        assert!(m[0] < p && p - m[0] < 40);
    }

    /// Un MKV real con sonido AC-3 se ve: VANTEL_MKV=<archivo> cargo test mkv_real -- --ignored --nocapture
    #[test]
    #[ignore]
    fn mkv_real() {
        let Some(ruta) = std::env::var_os("VANTEL_MKV") else { return };
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let Ok(gpu) = crate::render::Gpu::con_video() else { return eprintln!("saltada: sin tarjeta grafica") };
        let d3d: windows::Win32::Graphics::Direct3D11::ID3D11Device = gpu.dxgi.cast().unwrap();
        unsafe {
            let _ = d3d.cast::<windows::Win32::Graphics::Direct3D11::ID3D11Multithread>().unwrap().SetMultithreadProtected(true);
        }
        let probar = |sin: bool| {
            let (tx, rx) = std::sync::mpsc::channel();
            let r = crate::medios::Reproductor::nuevo(Some(&d3d), move |a| {
                let _ = tx.send(a);
            })
            .unwrap();
            if sin {
                r.abrir_sin_dolby(Path::new(&ruta)).expect("no trae Dolby").unwrap();
            } else {
                r.abrir(&ruta.to_string_lossy()).unwrap();
            }
            let t = std::time::Instant::now();
            while t.elapsed().as_secs() < 5 && r.pos() < 1.0 && r.error().is_none() {
                let _ = rx.recv_timeout(std::time::Duration::from_millis(50));
            }
            println!("sin dolby: {sin} pos {:.1} dura {:.1} error {:?}", r.pos(), r.dura(), r.error());
            (r.pos(), r.error())
        };
        println!("tal cual: {:?}", probar(false));
        let (pos, error) = probar(true);
        assert!(pos >= 1.0 && error.is_none());
    }
}

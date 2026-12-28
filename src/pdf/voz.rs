//! Leer en voz alta con la voz de Windows, desde lo elegido o desde la pagina que se mira hasta el
//! final. La palabra que suena queda elegida, para seguirla con la vista. Todo pasa en el equipo.

use windows::Win32::Media::Speech::*;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

use super::*;

pub const WM_VOZ: u32 = WM_APP + 62;

pub struct Lectura {
    voz: ISpVoice,
    pag: i32,
    /// Por cada letra UTF-16 que se le dio a la voz, a que letra de la pagina corresponde.
    mapa: Vec<usize>,
    /// Solo lo elegido: no sigue con la pagina que viene.
    solo: bool,
    /// Falta que el motor entregue el texto de la pagina.
    espera: bool,
}

pub fn activa(v: &Visor) -> bool {
    v.voz.is_some()
}

/// Empieza, o se calla si ya estaba leyendo.
pub fn alternar() {
    if con(|v| v.voz.take().is_some()).unwrap_or(false) {
        con(|v| v.sel = None);
        return pintar();
    }
    let Some(h) = con(|v| v.hwnd) else { return };
    let voz: Option<ISpVoice> = unsafe {
        CoCreateInstance(&SpVoice, None, CLSCTX_ALL).ok().filter(|z: &ISpVoice| {
            let i = |e: SPEVENTENUM| 1u64 << e.0;
            // Los dos bits que SAPI exige siempre (30 y 33).
            let ev = i(SPEI_END_INPUT_STREAM) | i(SPEI_WORD_BOUNDARY) | 1 << 30 | 1 << 33;
            z.SetNotifyWindowMessage(h, WM_VOZ, WPARAM(0), LPARAM(0)).is_ok() && z.SetInterest(ev, ev).is_ok()
        })
    };
    let Some(voz) = voz else {
        con(|v| avisar(v, crate::i18n::tr("Windows no tiene una voz instalada. Agrégala en Configuración > Hora e idioma > Voz.").into()));
        return pintar();
    };
    con(|v| {
        let t = leer::trozos(v);
        let pag = t.first().map_or(pagina_actual(v), |t| t.0);
        v.voz = Some(Lectura { voz, pag, mapa: Vec::new(), solo: !t.is_empty(), espera: false });
        let desde = t.first().map(|t| (t.1, t.2));
        decir(v, desde);
    });
    pintar();
}

/// Le da a la voz el texto de la pagina en curso (o un trozo); pasa de largo las paginas sin texto.
fn decir(v: &mut Visor, trozo: Option<(usize, usize)>) {
    loop {
        let Some(l) = v.voz.as_mut() else { return };
        if l.pag as usize >= v.tams.len() {
            v.voz = None;
            v.sel = None;
            return avisar(v, crate::i18n::tr("Fin del documento").into());
        }
        let Some(letras) = v.letras.get(&l.pag) else {
            // Al mirarla el motor manda su texto; sigue en `llego`.
            l.espera = true;
            let p = l.pag;
            return ir_a_pagina(v, p, true);
        };
        l.espera = false;
        let (a, b) = trozo.unwrap_or((0, letras.len()));
        let (t, mapa) = hablado(&letras[a..b.min(letras.len())], a);
        l.mapa = mapa;
        if String::from_utf16_lossy(&t).trim().is_empty() {
            l.pag += 1;
            if l.solo {
                v.voz = None;
                return;
            }
            continue;
        }
        let t: Vec<u16> = t.into_iter().chain([0]).collect();
        let ok = unsafe { l.voz.Speak(PCWSTR(t.as_ptr()), (SPF_ASYNC.0 | SPF_IS_NOT_XML.0) as u32, None).is_ok() };
        let p = l.pag;
        if !ok {
            v.voz = None;
            avisar(v, crate::i18n::tr("No se pudo leer en voz alta").into());
        } else if trozo.is_none() && pagina_actual(v) != p {
            ir_a_pagina(v, p, true);
        }
        return;
    }
}

/// El texto como se dice: los cortes de linea son espacios y las palabras cortadas se juntan.
pub fn hablado(l: &[marcas::Letra], desde: usize) -> (Vec<u16>, Vec<usize>) {
    let (mut t, mut mapa, mut i) = (Vec::new(), Vec::new(), 0);
    while i < l.len() {
        let c = l[i].c;
        if matches!(c, '\u{FFFE}' | '\u{00AD}') {
            i += if l.get(i + 1).is_some_and(|x| x.c == '\n') { 2 } else { 1 };
            continue;
        }
        let mut b = [0u16; 2];
        for u in (if c == '\n' { ' ' } else { c }).encode_utf16(&mut b) {
            t.push(*u);
            mapa.push(desde + i);
        }
        i += 1;
    }
    (t, mapa)
}

/// Llego el texto de una pagina.
pub fn llego(v: &mut Visor, pag: i32) {
    if v.voz.as_ref().is_some_and(|l| l.espera && l.pag == pag) {
        decir(v, None);
    }
}

/// La voz avanzo una palabra o termino.
pub fn aviso() {
    con(|v| {
        let Some(l) = v.voz.as_mut().filter(|l| !l.espera) else { return };
        let mut s = SPVOICESTATUS::default();
        if unsafe { l.voz.GetStatus(&mut s, std::ptr::null_mut()) }.is_err() {
            return;
        }
        if s.dwRunningState == SPRS_DONE.0 as u32 {
            if l.solo {
                v.voz = None;
                return;
            }
            l.pag += 1;
            return decir(v, None);
        }
        let (a, n) = (s.ulInputWordPos as usize, s.ulInputWordLen as usize);
        if let (true, Some(x), Some(y)) = (n > 0, l.mapa.get(a), l.mapa.get(a + n - 1)) {
            v.sel = Some(leer::Sel { a: (l.pag, *x), b: (l.pag, *y + 1) });
        }
    });
    pintar();
}

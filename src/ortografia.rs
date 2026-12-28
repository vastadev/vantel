//! Corrector ortografico: el que ya trae Windows, con sus diccionarios y las palabras que la persona
//! agrego. No manda nada a ninguna parte.
//!
//! Se revisa en el idioma del teclado y en los de Windows: una palabra se marca solo si esta mal en
//! todos, para que escribir en dos idiomas no llene el texto de rojo.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;

use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Globalization::*;
use windows::Win32::System::Com::*;

struct Corrector {
    idiomas: Vec<ISpellChecker>,
    /// Lo que ya se reviso: palabra -> esta bien.
    vistas: HashMap<String, bool>,
}

thread_local! {
    static C: RefCell<Option<Corrector>> = const { RefCell::new(None) };
}

unsafe fn cadena(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

/// Los idiomas en que se escribe, sin repetir: el del teclado primero.
fn mis_idiomas() -> Vec<String> {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
    let mut v = Vec::new();
    unsafe {
        let lang = (GetKeyboardLayout(0).0 as usize & 0xFFFF) as u32;
        let mut b = [0u16; 85];
        let n = LCIDToLocaleName(lang, Some(&mut b), 0);
        if n > 1 {
            v.push(String::from_utf16_lossy(&b[..n as usize - 1]));
        }
        let (mut n, mut largo) = (0, 0);
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, PWSTR::null(), &mut largo).is_ok() {
            let mut b = vec![0u16; largo as usize];
            if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, PWSTR(b.as_mut_ptr()), &mut largo).is_ok() {
                v.extend(String::from_utf16_lossy(&b).split('\0').filter(|x| !x.is_empty()).map(str::to_string));
            }
        }
    }
    let mut vistos = std::collections::HashSet::new();
    v.retain(|x| vistos.insert(x.clone()));
    v
}

fn con<R>(f: impl FnOnce(&mut Corrector) -> R) -> Option<R> {
    C.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            let idiomas = unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                CoCreateInstance::<_, ISpellCheckerFactory>(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)
                    .map(|f| mis_idiomas().iter().map(|i| HSTRING::from(i)).filter(|h| f.IsSupported(PCWSTR(h.as_ptr())).is_ok_and(|b| b.as_bool())).filter_map(|h| f.CreateSpellChecker(PCWSTR(h.as_ptr())).ok()).take(3).collect())
                    .unwrap_or_default()
            };
            *c = Some(Corrector { idiomas, vistas: HashMap::new() });
        }
        c.as_mut().filter(|c| !c.idiomas.is_empty()).map(f)
    })
}

/// Lo que se revisa: palabras de letras. Fuera quedan direcciones, siglas, numeros y codigo.
fn palabras(t: &str) -> Vec<Range<usize>> {
    let mut v = Vec::new();
    for (i, p) in t.split_whitespace().map(|p| (p.as_ptr() as usize - t.as_ptr() as usize, p)) {
        if p.contains(['@', '/', '\\', '_', '{', '}', '=', '<', '>']) || p.contains("://") || p.trim_end_matches(['.', ',']).contains('.') {
            continue;
        }
        let es = |c: char| c.is_alphabetic() || matches!(c, '\'' | '’');
        let mut desde = None;
        for (k, c) in p.char_indices().chain([(p.len(), ' ')]) {
            match (es(c), desde) {
                (true, None) => desde = Some(k),
                (false, Some(a)) => {
                    let w = p[a..k].trim_matches(['\'', '’']);
                    let a = i + (w.as_ptr() as usize - p.as_ptr() as usize);
                    let mayus = w.chars().filter(|c| c.is_uppercase()).count();
                    let con_numeros = p[k..].starts_with(|c: char| c.is_ascii_digit()) || p[..a - i].ends_with(|c: char| c.is_ascii_digit());
                    if w.chars().count() > 1 && mayus <= 1 && !con_numeros {
                        v.push(a..a + w.len());
                    }
                    desde = None;
                }
                _ => {}
            }
        }
    }
    v
}

/// Las palabras mal escritas (en bytes de `t`). `salvo`: donde esta el cursor, para no marcar la que se
/// esta escribiendo.
pub fn errores(t: &str, salvo: Option<usize>) -> Vec<Range<usize>> {
    let p = palabras(t);
    con(|c| {
        if c.vistas.len() > 20_000 {
            c.vistas.clear();
        }
        p.into_iter()
            .filter(|r| !salvo.is_some_and(|s| s >= r.start && s <= r.end))
            .filter(|r| {
                let w = &t[r.clone()];
                if let Some(b) = c.vistas.get(w) {
                    return !b;
                }
                let h = HSTRING::from(w);
                let bien = c.idiomas.iter().any(|i| unsafe {
                    i.Check(PCWSTR(h.as_ptr())).ok().is_none_or(|e| {
                        let mut x = None;
                        e.Next(&mut x) != windows::Win32::Foundation::S_OK || x.is_none()
                    })
                });
                c.vistas.insert(w.to_string(), bien);
                !bien
            })
            .collect()
    })
    .unwrap_or_default()
}

/// Hasta seis reemplazos, los mejores primero.
pub fn sugerencias(w: &str) -> Vec<String> {
    con(|c| {
        let h = HSTRING::from(w);
        let mut v: Vec<String> = Vec::new();
        for i in &c.idiomas {
            let Ok(e) = (unsafe { i.Suggest(PCWSTR(h.as_ptr())) }) else { continue };
            for _ in 0..4 {
                let mut p = [PWSTR::null()];
                let mut n = 0;
                unsafe {
                    let _ = e.Next(&mut p, Some(&mut n));
                    if n == 0 || p[0].is_null() {
                        break;
                    }
                    let s = cadena(p[0]);
                    if !v.contains(&s) {
                        v.push(s);
                    }
                }
            }
        }
        v.truncate(6);
        v
    })
    .unwrap_or_default()
}

/// La agrega al diccionario de Windows: vale para todos los programas.
pub fn agregar(w: &str) {
    con(|c| {
        if let Some(i) = c.idiomas.first() {
            let h = HSTRING::from(w);
            unsafe {
                let _ = i.Add(PCWSTR(h.as_ptr()));
            }
        }
        c.vistas.insert(w.into(), true);
    });
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn que_se_revisa() {
        let t = "Hola, «mundo» y ana@x.cl https://a.cl/b COVID x2y 3er l'eau fin.de casa's";
        let v: Vec<&str> = palabras(t).into_iter().map(|r| &t[r]).collect();
        assert_eq!(v, ["Hola", "mundo", "l'eau", "casa's"]);
    }

    #[test]
    fn corrige_con_windows() {
        let t = "zzqwxk";
        if con(|c| c.idiomas.len()).is_none() {
            return eprintln!("saltada: Windows no tiene diccionarios");
        }
        assert_eq!(errores(&format!("{t} "), None), [0..6]);
        // La que se esta escribiendo no se marca.
        assert!(errores(t, Some(6)).is_empty());
        assert!(sugerencias("computdora").len() + sugerencias("compputer").len() > 0);
    }
}

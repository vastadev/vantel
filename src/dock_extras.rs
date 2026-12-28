//! Lo que el dock ofrece ademas de abrir apps: las tareas propias de cada una (las de su lista de salto),
//! y el menu con iconos de una carpeta o un grupo.

use windows::core::{Interface, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PROPERTYKEY};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Tarea {
    pub nombre: String,
    pub ruta: String,
    pub args: String,
    pub carpeta: String,
}

/// El nombre del archivo donde Windows guarda la lista de una app: un CRC-64 de su identificador.
fn archivo_de(aumid: &str) -> String {
    const P: u64 = 0x92C6_4265_D321_39A4;
    let mut c = u64::MAX;
    for b in aumid.to_uppercase().encode_utf16().flat_map(|x| x.to_le_bytes()) {
        c ^= b as u64;
        for _ in 0..8 {
            c = if c & 1 == 1 { (c >> 1) ^ P } else { c >> 1 };
        }
    }
    format!("{c:x}.customDestinations-ms")
}

/// «Ventana nueva», «Ventana de incognito»… lo que la app puso en su lista de salto.
pub fn tareas(aumid: &str) -> Vec<Tarea> {
    let Some(p) = std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("Microsoft\\Windows\\Recent\\CustomDestinations").join(archivo_de(aumid))) else { return Vec::new() };
    std::fs::read(p).ok().map(|b| leer(&b)).unwrap_or_default()
}

fn leer(b: &[u8]) -> Vec<Tarea> {
    let mut v = Vec::new();
    unsafe {
        let Some(s) = SHCreateMemStream(Some(b)) else { return v };
        let bytes = |n: usize| -> Option<Vec<u8>> {
            let mut x = vec![0u8; n];
            let mut k = 0u32;
            (s.Read(x.as_mut_ptr() as *mut _, n as u32, Some(&mut k)).is_ok() && k as usize == n).then_some(x)
        };
        let n4 = || bytes(4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
        let cuerpo = || -> Option<()> {
            (n4()? == 2).then_some(())?;
            let cats = n4()?.min(20);
            n4()?;
            for _ in 0..cats {
                let tipo = n4()?;
                match tipo {
                    // Recientes o frecuentes: solo dice cual.
                    1 => {
                        n4()?;
                    }
                    0 | 2 => {
                        if tipo == 0 {
                            let l = bytes(2)?;
                            bytes(u16::from_le_bytes([l[0], l[1]]) as usize * 2)?;
                        }
                        for _ in 0..n4()?.min(60) {
                            let g = bytes(16)?;
                            let g = GUID::from_values(u32::from_le_bytes([g[0], g[1], g[2], g[3]]), u16::from_le_bytes([g[4], g[5]]), u16::from_le_bytes([g[6], g[7]]), [g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15]]);
                            // Solo accesos directos: nada mas se crea a partir de lo que diga el archivo.
                            if g != ShellLink {
                                return None;
                            }
                            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
                            l.cast::<IPersistStream>().ok()?.Load(&s).ok()?;
                            if tipo == 2 {
                                v.extend(tarea(&l));
                            }
                        }
                    }
                    _ => return None,
                }
                // Marca de fin de cada parte.
                n4()?;
            }
            Some(())
        };
        let mut cuerpo = cuerpo;
        let _ = cuerpo();
    }
    v.truncate(12);
    v
}

unsafe fn tarea(l: &IShellLinkW) -> Option<Tarea> {
    let texto = |f: &dyn Fn(&mut [u16]) -> bool| {
        let mut b = [0u16; 1024];
        if f(&mut b) { String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(0)]) } else { String::new() }
    };
    let titulo = l.cast::<IPropertyStore>().ok().and_then(|p| p.GetValue(&PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 }).ok()).map(|v| v.to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| texto(&|b| l.GetDescription(b).is_ok()));
    // «@C:\app.exe,-120»: el texto esta dentro del programa.
    let nombre = if titulo.starts_with('@') {
        texto(&|b| SHLoadIndirectString(&HSTRING::from(titulo.as_str()), b, None).is_ok())
    } else {
        titulo
    };
    let ruta = texto(&|b| l.GetPath(b, std::ptr::null_mut(), 0).is_ok());
    let t = Tarea { nombre, ruta, args: texto(&|b| l.GetArguments(b).is_ok()), carpeta: texto(&|b| l.GetWorkingDirectory(b).is_ok()) };
    (!t.nombre.is_empty() && !t.ruta.is_empty()).then_some(t)
}

pub fn correr(t: &Tarea) {
    unsafe {
        ShellExecuteW(None, windows::core::w!("open"), &HSTRING::from(t.ruta.as_str()), &HSTRING::from(t.args.as_str()), &HSTRING::from(t.carpeta.as_str()), SW_SHOWNORMAL);
    }
}

// ------------------------------------------------------------------------------- menu con iconos

/// El icono de algo del equipo, como mapa de bits con transparencia para un menu.
unsafe fn mapa(ruta: &str, lado: i32) -> Option<HBITMAP> {
    let mut i = SHFILEINFOW::default();
    let h = HSTRING::from(ruta);
    let ok = if ruta.starts_with("shell:") {
        let mut pidl = std::ptr::null_mut();
        SHParseDisplayName(&h, None, &mut pidl, 0, None).ok()?;
        let r = SHGetFileInfoW(PCWSTR(pidl as *const u16), Default::default(), Some(&mut i), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_SMALLICON | SHGFI_PIDL);
        CoTaskMemFree(Some(pidl as *const _));
        r
    } else {
        SHGetFileInfoW(&h, Default::default(), Some(&mut i), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | if lado > 20 { SHGFI_LARGEICON } else { SHGFI_SMALLICON })
    };
    if ok == 0 || i.hIcon.is_invalid() {
        return None;
    }
    let dc = CreateCompatibleDC(None);
    let bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: lado, biHeight: -lado, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut px = std::ptr::null_mut();
    let b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut px, None, 0).ok()?;
    let v = SelectObject(dc, b);
    let _ = DrawIconEx(dc, 0, 0, i.hIcon, lado, lado, 0, None, DI_NORMAL);
    SelectObject(dc, v);
    let _ = DeleteDC(dc);
    let _ = DestroyIcon(i.hIcon);
    Some(b)
}

/// Lo de adentro de una carpeta: primero las carpetas, por nombre, sin lo oculto.
pub fn contenido(dir: &std::path::Path, max: usize) -> Vec<(String, String)> {
    use std::os::windows::fs::MetadataExt;
    let mut v: Vec<(bool, String, String)> = std::fs::read_dir(dir).into_iter().flatten().flatten().take(4000).filter_map(|e| {
        let m = e.metadata().ok()?;
        if m.file_attributes() & 0x6 != 0 {
            return None;
        }
        let p = e.path();
        let n = if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk") || x.eq_ignore_ascii_case("url")) { p.file_stem()? } else { p.file_name()? }.to_string_lossy().to_string();
        Some((!m.is_dir(), n, p.display().to_string()))
    }).collect();
    v.sort_by_cached_key(|x| (x.0, x.1.to_lowercase()));
    v.truncate(max);
    v.into_iter().map(|x| (x.1, x.2)).collect()
}

/// Muestra `lista` (nombre, ruta) con sus iconos y devuelve cual se eligio. `extra`: una opcion al final.
pub fn elegir(hwnd: HWND, lista: &[(String, String)], extra: Option<&str>, alinear: TRACK_POPUP_MENU_FLAGS) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu().ok()?;
        let lado = GetSystemMetrics(SM_CXSMICON).max(16);
        let mut mapas = Vec::new();
        for (i, (n, r)) in lista.iter().enumerate() {
            // Un «&» subrayaria la letra que sigue.
            let mut t: Vec<u16> = n.chars().take(60).collect::<String>().replace('&', "&&").encode_utf16().chain([0]).collect();
            let b = mapa(r, lado);
            let x = MENUITEMINFOW { cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_ID | MIIM_STRING | MIIM_BITMAP, wID: i as u32 + 1, dwTypeData: PWSTR(t.as_mut_ptr()), hbmpItem: b.unwrap_or_default(), ..Default::default() };
            let _ = InsertMenuItemW(m, i as u32, true, &x);
            mapas.extend(b);
        }
        if let Some(t) = extra {
            if !lista.is_empty() {
                let _ = AppendMenuW(m, MF_SEPARATOR, 0, None);
            }
            let _ = AppendMenuW(m, MF_STRING, lista.len() + 1, &HSTRING::from(t));
        }
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(hwnd);
        let c = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | alinear, pt.x, pt.y, 0, hwnd, None).0 as usize;
        let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(m);
        for b in mapas {
            let _ = DeleteObject(b);
        }
        c.checked_sub(1)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lista_de_salto() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        // El de Chrome es un valor conocido.
        assert_eq!(archivo_de("Chrome"), "5d696d521de238c3.customDestinations-ms");
        // Una lista armada igual que las de Windows: una parte «tareas» con un acceso directo.
        let b = unsafe {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            l.SetPath(windows::core::w!("C:\\Windows\\notepad.exe")).unwrap();
            l.SetArguments(windows::core::w!("/nuevo")).unwrap();
            l.SetDescription(windows::core::w!("Ventana nueva")).unwrap();
            let s = SHCreateMemStream(None).unwrap();
            l.cast::<IPersistStream>().unwrap().Save(&s, true).unwrap();
            let mut n = 0u64;
            s.Seek(0, STREAM_SEEK_END, Some(&mut n)).unwrap();
            s.Seek(0, STREAM_SEEK_SET, None).unwrap();
            let mut lnk = vec![0u8; n as usize];
            s.Read(lnk.as_mut_ptr() as *mut _, n as u32, None).unwrap();
            let mut b: Vec<u8> = [2u32, 1, 0, 2, 1].iter().flat_map(|x| x.to_le_bytes()).collect();
            b.extend(ShellLink.data1.to_le_bytes().iter().chain(&ShellLink.data2.to_le_bytes()).chain(&ShellLink.data3.to_le_bytes()).chain(&ShellLink.data4));
            b.extend(lnk);
            b.extend(0xBABF_FBABu32.to_le_bytes());
            b
        };
        let t = leer(&b);
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].nombre.as_str(), t[0].args.as_str(), t[0].ruta.to_lowercase().as_str()), ("Ventana nueva", "/nuevo", "c:\\windows\\notepad.exe"));
        assert!(leer(b"cualquier cosa").is_empty() && leer(&[]).is_empty());
    }

    #[test]
    fn carpetas_primero() {
        let d = std::env::temp_dir().join(format!("vantel-dock-{}", std::process::id()));
        std::fs::create_dir_all(d.join("Zeta")).unwrap();
        for n in ["b.txt", "A.lnk"] {
            std::fs::write(d.join(n), "x").unwrap();
        }
        assert_eq!(contenido(&d, 10).into_iter().map(|x| x.0).collect::<Vec<_>>(), ["Zeta", "A", "b.txt"]);
        assert_eq!(contenido(&d, 1).len(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }
}

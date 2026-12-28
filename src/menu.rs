//! Menu contextual propio, con el aspecto de Vantel y una fila de iconos arriba.
//!
//! Recibe un menu de Windows ya armado (`HMENU`) y lo muestra: las ventanas siguen construyendo sus
//! menus como siempre y solo cambian quien los dibuja. Se maneja con el mouse o el teclado. Si hay un
//! lector de pantalla encendido se usa el menu de Windows, que esos programas saben leer.

use std::time::{Duration, Instant};

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{ID2D1DeviceContext, D2D1_ROUNDED_RECT};
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::render::{self, rect, Gpu, Surface};

const CLASE: PCWSTR = w!("Vantel_Menu");
const FILA: f32 = 32.0;
const SEP: f32 = 9.0;
const BORDE: f32 = 6.0;
const TIRA: f32 = 58.0;

/// Accion de la fila de arriba: lo que devuelve, su simbolo, su nombre y si se puede usar.
pub struct Icono {
    pub id: usize,
    pub simbolo: char,
    pub nombre: &'static str,
    pub activo: bool,
}

#[derive(Clone)]
struct Op {
    id: usize,
    texto: String,
    atajo: String,
    gris: bool,
    marcada: bool,
    sep: bool,
    sub: Vec<Op>,
}

fn leer(m: HMENU, nivel: u32) -> Vec<Op> {
    let mut v: Vec<Op> = Vec::new();
    unsafe {
        for i in 0..GetMenuItemCount(m).max(0) as u32 {
            let mut b = vec![0u16; 512];
            let mut x = MENUITEMINFOW { cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32, fMask: MIIM_FTYPE | MIIM_ID | MIIM_STATE | MIIM_SUBMENU | MIIM_STRING, dwTypeData: PWSTR(b.as_mut_ptr()), cch: b.len() as u32 - 1, ..Default::default() };
            if GetMenuItemInfoW(m, i, true, &mut x).is_err() {
                continue;
            }
            let t = String::from_utf16_lossy(&b[..x.cch as usize]);
            let (t, a) = t.split_once('\t').unwrap_or((&t, ""));
            let sep = x.fType.contains(MFT_SEPARATOR);
            // Dos separadores seguidos, o uno al principio, no dicen nada.
            if sep && v.last().is_none_or(|u| u.sep) {
                continue;
            }
            v.push(Op {
                id: x.wID as usize,
                // «&&» es un «&» de verdad; uno solo marca la tecla rapida.
                texto: t.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&"),
                atajo: a.to_string(),
                gris: x.fState.0 & (MFS_GRAYED.0 | MFS_DISABLED.0) != 0,
                marcada: x.fState.contains(MFS_CHECKED),
                sep,
                sub: if x.hSubMenu.is_invalid() || nivel > 4 { Vec::new() } else { leer(x.hSubMenu, nivel + 1) },
            });
        }
    }
    while v.last().is_some_and(|u| u.sep) {
        v.pop();
    }
    v
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Sitio {
    Icono(usize),
    Fila(usize),
}

struct Nivel {
    h: HWND,
    s: Option<Surface>,
    ops: Vec<Op>,
    sel: Option<Sitio>,
    /// Esquina en la pantalla y tamano, en pixeles.
    x: i32,
    y: i32,
    an: f32,
    al: f32,
    /// Fila de la que salio (en el nivel anterior).
    de: usize,
    scroll: f32,
}

struct Menu<'a> {
    gpu: &'a Gpu,
    d: f32,
    iconos: &'a [Icono],
    niveles: Vec<Nivel>,
}

thread_local! {
    static GPU: std::cell::RefCell<Option<std::rc::Rc<Gpu>>> = const { std::cell::RefCell::new(None) };
}

fn mezcla(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: a.r + (b.r - a.r) * t, g: a.g + (b.g - a.g) * t, b: a.b + (b.b - a.b) * t, a: 1.0 }
}

impl Menu<'_> {
    fn letra(&self, tam: f32) -> Option<IDWriteTextFormat> {
        let t = crate::tema::t();
        let f = render::text_format(&self.gpu.dwrite, if t.refinado { t.fuente } else { "Segoe UI Variable Text" }, tam * self.d, false).ok()?;
        unsafe {
            let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
        }
        Some(f)
    }

    fn tira(&self, nivel: usize) -> f32 {
        if nivel == 0 && !self.iconos.is_empty() { (TIRA + SEP) * self.d } else { 0.0 }
    }

    fn medir(&self, ops: &[Op], nivel: usize) -> (f32, f32) {
        let d = self.d;
        let f = self.letra(13.5);
        let an = |t: &str| f.as_ref().map(|f| render::medir(&self.gpu.dwrite, f, t)).unwrap_or(80.0);
        let t = ops.iter().map(|o| an(&o.texto)).fold(0.0, f32::max);
        let a = ops.iter().map(|o| if o.sub.is_empty() { an(&o.atajo) } else { 14.0 * d }).fold(0.0, f32::max);
        let mut w = t + a + (34.0 + 18.0 + if a > 0.0 { 28.0 } else { 0.0 }) * d;
        if nivel == 0 {
            w = w.max(self.iconos.len() as f32 * 58.0 * d);
        }
        let h: f32 = ops.iter().map(|o| if o.sep { SEP } else { FILA } * d).sum();
        (w.clamp(150.0 * d, 520.0 * d) + BORDE * 2.0 * d, h + BORDE * 2.0 * d + self.tira(nivel))
    }

    fn fila(&self, n: &Nivel, nivel: usize, i: usize) -> D2D_RECT_F {
        let d = self.d;
        let y = BORDE * d + self.tira(nivel) - n.scroll + n.ops[..i].iter().map(|o| if o.sep { SEP } else { FILA } * d).sum::<f32>();
        rect(BORDE * d, y, n.an - BORDE * d, y + if n.ops[i].sep { SEP } else { FILA } * d)
    }

    fn icono(&self, n: &Nivel, i: usize) -> D2D_RECT_F {
        let d = self.d;
        let paso = (n.an - BORDE * 2.0 * d) / self.iconos.len().max(1) as f32;
        rect(BORDE * d + paso * i as f32, BORDE * d, BORDE * d + paso * (i + 1) as f32, (BORDE + TIRA) * d)
    }

    fn sitio(&self, k: usize, x: f32, y: f32) -> Option<Sitio> {
        let n = &self.niveles[k];
        if k == 0 {
            if let Some(i) = (0..self.iconos.len()).find(|i| dentro(&self.icono(n, *i), x, y)) {
                return Some(Sitio::Icono(i));
            }
        }
        (0..n.ops.len()).find(|i| !n.ops[*i].sep && dentro(&self.fila(n, k, *i), x, y)).map(Sitio::Fila)
    }

    fn dibujar(&self, k: usize, dc: &ID2D1DeviceContext) {
        let (n, d) = (&self.niveles[k], self.d);
        let t = crate::tema::t();
        let tinta = D2D1_COLOR_F { a: 1.0, ..t.texto };
        let fondo = mezcla(t.panel_arriba, tinta, 0.04);
        let (suave, apagada) = (mezcla(fondo, tinta, 0.62), mezcla(fondo, tinta, 0.32));
        let texto = |tam: f32, s: &str, r: D2D_RECT_F, c: D2D1_COLOR_F, al| {
            if let Some(f) = self.letra(tam) {
                render::draw_text(dc, &f, s, r, c, al);
            }
        };
        let simbolo = |s: char, tam: f32, r: D2D_RECT_F, c: D2D1_COLOR_F| {
            if let Ok(f) = render::text_format(&self.gpu.dwrite, crate::iconos::simbolos(), tam * d, false) {
                unsafe {
                    let _ = f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
                    let _ = f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                }
                render::draw_text(dc, &f, &s.to_string(), r, c, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        };
        let caja = |r: D2D_RECT_F, radio: f32, c: D2D1_COLOR_F| {
            if let Ok(b) = render::pincel(dc, &c) {
                unsafe { dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radio * d, radiusY: radio * d }, &b) };
            }
        };
        let sobre = mezcla(fondo, tinta, 0.10);
        unsafe { dc.Clear(Some(&fondo)) };
        for (i, o) in n.ops.iter().enumerate() {
            let r = self.fila(n, k, i);
            if r.bottom < 0.0 || r.top > n.al {
                continue;
            }
            if o.sep {
                let y = ((r.top + r.bottom) / 2.0).round();
                caja(rect(r.left + 6.0 * d, y, r.right - 6.0 * d, y + 1.0), 0.0, mezcla(fondo, tinta, 0.12));
                continue;
            }
            let abierta = self.niveles.get(k + 1).is_some_and(|s| s.de == i);
            if n.sel == Some(Sitio::Fila(i)) || abierta {
                caja(r, 6.0, sobre);
            }
            let c = if o.gris { apagada } else { tinta };
            if o.marcada {
                simbolo('\u{E73E}', 12.0, rect(r.left + 4.0 * d, r.top, r.left + 28.0 * d, r.bottom), crate::tema::acento());
            }
            texto(13.5, &o.texto, rect(r.left + 30.0 * d, r.top, r.right - 10.0 * d, r.bottom), c, DWRITE_TEXT_ALIGNMENT_LEADING);
            if !o.sub.is_empty() {
                simbolo('\u{E76C}', 9.5, rect(r.right - 26.0 * d, r.top, r.right - 6.0 * d, r.bottom), if o.gris { apagada } else { suave });
            } else if !o.atajo.is_empty() {
                texto(12.0, &o.atajo, rect(r.left, r.top, r.right - 12.0 * d, r.bottom), if o.gris { apagada } else { suave }, DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
        }
        if k == 0 && !self.iconos.is_empty() {
            let y = (BORDE + TIRA + SEP / 2.0) * d;
            caja(rect(0.0, 0.0, n.an, y), 0.0, fondo);
            caja(rect((BORDE + 6.0) * d, y.round(), n.an - (BORDE + 6.0) * d, y.round() + 1.0), 0.0, mezcla(fondo, tinta, 0.12));
            for (i, o) in self.iconos.iter().enumerate() {
                let r = self.icono(n, i);
                if n.sel == Some(Sitio::Icono(i)) && o.activo {
                    caja(rect(r.left + 2.0 * d, r.top, r.right - 2.0 * d, r.bottom), 8.0, sobre);
                }
                simbolo(o.simbolo, 17.0, rect(r.left, r.top + 4.0 * d, r.right, r.top + 36.0 * d), if o.activo { tinta } else { apagada });
                texto(10.5, o.nombre, rect(r.left, r.top + 34.0 * d, r.right, r.bottom - 4.0 * d), if o.activo { suave } else { apagada }, DWRITE_TEXT_ALIGNMENT_CENTER);
            }
        }
    }

    fn pintar(&mut self, k: usize) {
        let Some(s) = self.niveles[k].s.take() else { return };
        unsafe {
            s.dc.BeginDraw();
            self.dibujar(k, &s.dc);
            if s.dc.EndDraw(None, None).is_ok() {
                let _ = s.present();
            }
        }
        self.niveles[k].s = Some(s);
    }

    /// Abre un nivel en (x, y). Si no cabe, se da vuelta hacia el otro lado de `ancla`.
    fn abrir(&mut self, ops: Vec<Op>, x: i32, y: i32, ancla: Option<RECT>, de: usize) {
        let k = self.niveles.len();
        let (an, al) = self.medir(&ops, k);
        let m = unsafe {
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST), &mut mi);
            mi.rcWork
        };
        let al = al.min((m.bottom - m.top) as f32 - 8.0);
        let (w, h) = (an.ceil() as i32, al.ceil() as i32);
        let x = if x + w > m.right {
            match ancla {
                Some(r) => r.left - w,
                None => x - w,
            }
        } else {
            x
        };
        let x = x.clamp(m.left, (m.right - w).max(m.left));
        let y = if y + h > m.bottom && ancla.is_none() && y - h >= m.top { y - h } else { y.clamp(m.top, (m.bottom - h).max(m.top)) };
        unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            static UNA: std::sync::Once = std::sync::Once::new();
            UNA.call_once(|| {
                let c = WNDCLASSEXW { cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, style: CS_DROPSHADOW, lpfnWndProc: Some(wndproc), hInstance: hinst.into(), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), lpszClassName: CLASE, ..Default::default() };
                RegisterClassExW(&c);
            });
            let Ok(hw) = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP, CLASE, w!(""), WS_POPUP, x, y, w, h, None, None, hinst, None) else { return };
            // Esquinas redondeadas y borde fino, como los menus de Windows 11.
            let t = crate::tema::t();
            let b = mezcla(t.panel_arriba, D2D1_COLOR_F { a: 1.0, ..t.texto }, 0.2);
            let col = (b.r * 255.0) as u32 | ((b.g * 255.0) as u32) << 8 | ((b.b * 255.0) as u32) << 16;
            for (que, v) in [(33, if t.clasico { 1u32 } else { 2 }), (34, col)] {
                let _ = DwmSetWindowAttribute(hw, DWMWINDOWATTRIBUTE(que), &v as *const u32 as *const _, 4);
            }
            let s = Surface::new(self.gpu, hw, w as u32, h as u32).ok();
            self.niveles.push(Nivel { h: hw, s, ops, sel: None, x, y, an: w as f32, al: h as f32, de, scroll: 0.0 });
            self.pintar(k);
            let _ = ShowWindow(hw, SW_SHOWNOACTIVATE);
        }
    }

    fn cerrar_desde(&mut self, k: usize) {
        while self.niveles.len() > k {
            if let Some(n) = self.niveles.pop() {
                if let Some(s) = &n.s {
                    render::olvidar(&s.dc);
                }
                drop(n.s);
                unsafe {
                    let _ = DestroyWindow(n.h);
                }
            }
        }
    }

    fn abrir_sub(&mut self, k: usize, i: usize, con_teclado: bool) {
        if self.niveles.get(k + 1).is_some_and(|n| n.de == i) || self.niveles[k].ops[i].gris {
            return;
        }
        self.cerrar_desde(k + 1);
        let (ops, r) = (self.niveles[k].ops[i].sub.clone(), self.fila(&self.niveles[k], k, i));
        let n = &self.niveles[k];
        let ancla = RECT { left: n.x + 4, top: n.y, right: n.x + n.an as i32, bottom: n.y };
        let (x, y) = (ancla.right - 4, n.y + (r.top - BORDE * self.d) as i32);
        self.abrir(ops, x, y, Some(ancla), i);
        if con_teclado {
            self.mover(k + 1, 1);
        }
        self.pintar(k);
    }

    /// Pasa a la fila siguiente o anterior que se pueda elegir.
    fn mover(&mut self, k: usize, d: i32) {
        let n = &self.niveles[k];
        let l = n.ops.len() as i32;
        if l == 0 {
            return;
        }
        let mut i = match n.sel {
            Some(Sitio::Fila(i)) => i as i32,
            _ if d > 0 => -1,
            _ => l,
        };
        for _ in 0..l {
            i = (i + d).rem_euclid(l);
            if !n.ops[i as usize].sep {
                break;
            }
        }
        self.niveles[k].sel = Some(Sitio::Fila(i as usize));
        // Si el menu no cabe entero, se corre para mostrar la elegida.
        let r = self.fila(&self.niveles[k], k, i as usize);
        let (arriba, abajo) = (BORDE * self.d + self.tira(k), self.niveles[k].al - BORDE * self.d);
        if r.top < arriba {
            self.niveles[k].scroll -= arriba - r.top;
        } else if r.bottom > abajo {
            self.niveles[k].scroll += r.bottom - abajo;
        }
        self.pintar(k);
    }

    fn elegir(&mut self, k: usize, s: Sitio, con_teclado: bool) -> Option<usize> {
        match s {
            Sitio::Icono(i) => self.iconos.get(i).filter(|o| o.activo).map(|o| o.id),
            Sitio::Fila(i) => {
                let o = &self.niveles[k].ops[i];
                if o.gris {
                    None
                } else if o.sub.is_empty() {
                    Some(o.id)
                } else {
                    self.abrir_sub(k, i, con_teclado);
                    None
                }
            }
        }
    }

    /// Nivel que hay bajo ese punto de la pantalla, y el punto dentro de el.
    fn bajo(&self, p: POINT) -> Option<(usize, f32, f32)> {
        self.niveles.iter().enumerate().rev().map(|(k, n)| (k, (p.x - n.x) as f32, (p.y - n.y) as f32)).find(|(k, x, y)| *x >= 0.0 && *y >= 0.0 && *x < self.niveles[*k].an && *y < self.niveles[*k].al)
    }

    fn correr(&mut self, dueno: HWND) -> usize {
        // Al abrirse bajo el mouse, soltar el boton no debe elegir nada.
        let inicio = Instant::now();
        let mut espera: Option<(usize, usize, Instant)> = None;
        let mut raton = POINT { x: i32::MIN, y: 0 };
        unsafe {
            SetCapture(self.niveles[0].h);
            SetTimer(self.niveles[0].h, 1, 40, None);
            let mut m = MSG::default();
            let r = loop {
                if !GetMessageW(&mut m, None, 0, 0).as_bool() {
                    PostQuitMessage(m.wParam.0 as i32);
                    break 0;
                }
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                match m.message {
                    WM_KEYDOWN | WM_SYSKEYDOWN => {
                        let k = self.niveles.len() - 1;
                        match VIRTUAL_KEY(m.wParam.0 as u16) {
                            VK_ESCAPE if k == 0 => break 0,
                            VK_LEFT if k == 0 => {
                                if let Some(Sitio::Icono(i)) = self.niveles[0].sel {
                                    self.niveles[0].sel = Some(Sitio::Icono(i.saturating_sub(1)));
                                    self.pintar(0);
                                }
                            }
                            VK_ESCAPE | VK_LEFT => {
                                self.cerrar_desde(k);
                                self.pintar(k - 1);
                            }
                            VK_DOWN => self.mover(k, 1),
                            // Desde la primera fila se sube a los iconos.
                            VK_UP if k == 0 && !self.iconos.is_empty() && matches!(self.niveles[0].sel, Some(Sitio::Fila(0))) => {
                                self.niveles[0].sel = Some(Sitio::Icono(0));
                                self.pintar(0);
                            }
                            VK_UP => self.mover(k, -1),
                            VK_RIGHT => match self.niveles[k].sel {
                                Some(Sitio::Icono(i)) => {
                                    self.niveles[0].sel = Some(Sitio::Icono((i + 1).min(self.iconos.len() - 1)));
                                    self.pintar(0);
                                }
                                Some(Sitio::Fila(i)) if !self.niveles[k].ops[i].sub.is_empty() => self.abrir_sub(k, i, true),
                                _ => {}
                            },
                            VK_RETURN | VK_SPACE => {
                                if let Some(x) = self.niveles[k].sel.and_then(|s| self.elegir(k, s, true)) {
                                    break x;
                                }
                            }
                            VK_MENU | VK_LWIN | VK_RWIN | VK_F10 => break 0,
                            _ => {
                                // Una letra salta a la siguiente opcion que empieza con ella.
                                let _ = TranslateMessage(&m);
                            }
                        }
                    }
                    WM_CHAR => {
                        let (k, c) = (self.niveles.len() - 1, char::from_u32(m.wParam.0 as u32).unwrap_or(' ').to_lowercase().next());
                        let n = &self.niveles[k];
                        let desde = if let Some(Sitio::Fila(i)) = n.sel { i + 1 } else { 0 };
                        let l = n.ops.len();
                        if let Some(i) = (0..l).map(|i| (i + desde) % l).find(|i| !n.ops[*i].sep && n.ops[*i].texto.chars().next().and_then(|x| x.to_lowercase().next()) == c) {
                            self.niveles[k].sel = Some(Sitio::Fila(i));
                            self.pintar(k);
                        }
                    }
                    WM_KEYUP | WM_SYSKEYUP | WM_SYSCHAR => {}
                    WM_MOUSEMOVE | WM_NCMOUSEMOVE => {
                        if (p.x, p.y) == (raton.x, raton.y) {
                            continue;
                        }
                        raton = p;
                        let Some((k, x, y)) = self.bajo(p) else { continue };
                        let s = self.sitio(k, x, y);
                        if self.niveles[k].sel != s {
                            self.niveles[k].sel = s;
                            self.pintar(k);
                            // Los submenus se abren y cierran con una pausa, para poder cruzar en diagonal.
                            espera = match s {
                                Some(Sitio::Fila(i)) => Some((k, i, Instant::now())),
                                _ => None,
                            };
                        }
                    }
                    WM_MOUSEWHEEL => {
                        if let Some((k, ..)) = self.bajo(p) {
                            let (_, total) = self.medir(&self.niveles[k].ops, k);
                            let n = &mut self.niveles[k];
                            n.scroll = (n.scroll - ((m.wParam.0 >> 16) as i16 as f32 / 120.0) * 60.0 * self.d).clamp(0.0, (total - n.al).max(0.0));
                            self.pintar(k);
                        }
                    }
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => {
                        if self.bajo(p).is_none() {
                            break 0;
                        }
                    }
                    WM_LBUTTONUP | WM_RBUTTONUP => {
                        if inicio.elapsed() < Duration::from_millis(250) {
                            continue;
                        }
                        if let Some((k, x, y)) = self.bajo(p) {
                            if let Some(r) = self.sitio(k, x, y).and_then(|s| self.elegir(k, s, false)) {
                                break r;
                            }
                        }
                    }
                    WM_TIMER if m.hwnd == self.niveles[0].h => {
                        if let Some((k, i, _)) = espera.filter(|e| e.2.elapsed() > Duration::from_millis(180)) {
                            espera = None;
                            if k < self.niveles.len() {
                                if self.niveles[k].ops.get(i).is_some_and(|o| !o.sub.is_empty()) {
                                    self.abrir_sub(k, i, false);
                                } else if self.niveles.len() > k + 1 {
                                    self.cerrar_desde(k + 1);
                                    self.pintar(k);
                                }
                            }
                        }
                        // Se cambio de ventana (Alt+Tab, un aviso): el menu se va.
                        if GetForegroundWindow() != dueno || GetCapture() != self.niveles[0].h {
                            break 0;
                        }
                    }
                    _ => {
                        let _ = TranslateMessage(&m);
                        DispatchMessageW(&m);
                    }
                }
            };
            let _ = KillTimer(self.niveles[0].h, 1);
            let _ = ReleaseCapture();
            r
        }
    }
}

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    DefWindowProcW(h, m, w, l)
}

fn dentro(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn lector_de_pantalla() -> bool {
    let mut b = BOOL(0);
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some(&mut b as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    b.as_bool()
}

/// Muestra el menu en (x, y) y devuelve lo elegido (0 = nada). No destruye `m`.
pub fn seguir(m: HMENU, x: i32, y: i32, dueno: HWND, iconos: &[Icono]) -> usize {
    seguir_con(m, x, y, dueno, iconos, false)
}

/// Con `arriba`, el menu termina en `y` en vez de empezar ahi (los de una barra de abajo).
pub fn seguir_con(m: HMENU, x: i32, y: i32, dueno: HWND, iconos: &[Icono], arriba: bool) -> usize {
    let nativo = |m: HMENU| unsafe {
        for (i, o) in iconos.iter().enumerate() {
            let _ = InsertMenuW(m, i as u32, MF_BYPOSITION | MF_STRING | if o.activo { MF_ENABLED } else { MF_GRAYED }, o.id, &HSTRING::from(o.nombre));
        }
        TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | if arriba { TPM_BOTTOMALIGN } else { TPM_TOPALIGN }, x, y, 0, dueno, None).0 as usize
    };
    unsafe {
        if lector_de_pantalla() || GetForegroundWindow() != dueno {
            return nativo(m);
        }
    }
    let gpu = GPU.with(|g| {
        let mut g = g.borrow_mut();
        if g.is_none() {
            *g = Gpu::new().ok().map(std::rc::Rc::new);
        }
        g.clone()
    });
    let Some(gpu) = gpu else { return nativo(m) };
    let ops = leer(m, 0);
    if ops.is_empty() && iconos.is_empty() {
        return 0;
    }
    crate::tema::fijar(&crate::config::cargar().barra.estilo);
    let d = unsafe { GetDpiForWindow(dueno) }.max(96) as f32 / 96.0;
    let mut me = Menu { gpu: &gpu, d, iconos, niveles: Vec::new() };
    let y = if arriba { y - me.medir(&ops, 0).1 as i32 } else { y };
    me.abrir(ops, x, y, None, 0);
    if me.niveles.first().is_none_or(|n| n.s.is_none()) {
        // La tarjeta grafica se reinicio: se arma de nuevo la proxima vez.
        me.cerrar_desde(0);
        GPU.with(|g| *g.borrow_mut() = None);
        return nativo(m);
    }
    let r = me.correr(dueno);
    me.cerrar_desde(0);
    r
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn foto_menu() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
            let (m, s) = (CreatePopupMenu().unwrap(), CreatePopupMenu().unwrap());
            let _ = AppendMenuW(s, MF_STRING, 50, w!("JPEG"));
            for (f, id, t) in [(MF_SEPARATOR, 0, ""), (MF_STRING, 1, "Abrir\tEntrar"), (MF_STRING, 2, "Duplicar\tCtrl+D"), (MF_SEPARATOR, 0, ""), (MF_SEPARATOR, 0, ""), (MF_STRING | MF_CHECKED, 3, "Siempre encima"), (MF_STRING | MF_GRAYED, 4, "Pegar && listo\tCtrl+V"), (MF_STRING, 5, "Convertir…")] {
                let _ = AppendMenuW(m, f, id, &HSTRING::from(t));
            }
            let _ = AppendMenuW(m, MF_POPUP, s.0 as usize, w!("Comprimir"));
            let ops = leer(m, 0);
            let _ = DestroyMenu(m);
            assert_eq!(ops.len(), 7);
            assert_eq!((ops[0].texto.as_str(), ops[0].atajo.as_str()), ("Abrir", "Entrar"));
            assert_eq!(ops[4].texto, "Pegar & listo");
            assert!(ops[2].sep && ops[3].marcada && ops[4].gris && ops[6].sub.len() == 1);
            crate::tema::fijar("notched");
            let Ok(gpu) = Gpu::new() else { return eprintln!("saltada: sin tarjeta gráfica") };
            let ic = |id, simbolo, nombre, activo| Icono { id, simbolo, nombre, activo };
            let iconos = [ic(10, '\u{E8C6}', "Cortar", true), ic(11, '\u{E8C8}', "Copiar", true), ic(12, '\u{E77F}', "Pegar", false), ic(13, '\u{E8AC}', "Renombrar", true), ic(14, '\u{E72D}', "Compartir", true), ic(15, '\u{E74D}', "Borrar", true)];
            let mut me = Menu { gpu: &gpu, d: 1.0, iconos: &iconos, niveles: Vec::new() };
            let (an, al) = me.medir(&ops, 0);
            me.niveles.push(Nivel { h: HWND::default(), s: None, ops, sel: Some(Sitio::Fila(1)), x: 0, y: 0, an, al, de: 0, scroll: 0.0 });
            let f = me.fila(&me.niveles[0], 0, 1);
            assert_eq!(me.sitio(0, 60.0, (f.top + f.bottom) / 2.0), Some(Sitio::Fila(1)));
            assert_eq!(me.sitio(0, 20.0, 20.0), Some(Sitio::Icono(0)));
            // Al bajar desde la ultima vuelve a la primera, saltando separadores.
            me.mover(0, 1);
            assert_eq!(me.niveles[0].sel, Some(Sitio::Fila(3)));
            me.niveles[0].sel = Some(Sitio::Fila(1));
            let px = crate::video::pintar_aparte(&gpu, an as u32, al as u32, |dc| me.dibujar(0, dc)).unwrap();
            let dir = std::env::var_os("VANTEL_FOTOS").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
            crate::imagenes::guardar_png(&dir.join("menu.png"), an as u32, al as u32, &px).unwrap();
        }
    }
}

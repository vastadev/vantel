//! Mensajes de la ventana del explorador: marco propio, mouse, rueda, teclado y avisos de los
//! hilos (carpeta leida, tamano calculado, operacion terminada).

use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

use super::*;

/// No viene en el crate windows con estas features.
const WM_MOUSELEAVE: u32 = 0x02A3;

pub(super) fn zona_en(x: f32, y: f32) -> Option<Zona> {
    con(|e| {
        // Las zonas mas especificas (cerrar pestana, segmentos, filas) se agregaron antes que su
        // contenedor; el espacio libre de un panel se busca al final.
        let dentro = |r: &D2D_RECT_F| x >= r.left && x < r.right && y >= r.top && y < r.bottom;
        e.zonas
            .iter()
            .find(|(z, r)| !matches!(z, Zona::Lista(_)) && dentro(r))
            .or_else(|| e.zonas.iter().find(|(z, r)| matches!(z, Zona::Lista(_)) && dentro(r)))
            .map(|(z, _)| z.clone())
    })
    .flatten()
}

/// Panel de una zona (para darle el foco al tocarlo).
fn lado_de(z: &Zona) -> Option<usize> {
    match z {
        Zona::Fila(l, _) | Zona::Lista(l) | Zona::Columna(l, _) => Some(*l),
        _ => None,
    }
}

fn clic(z: Zona, ctrl: bool, shift: bool, doble: bool) {
    // Un clic fuera del campo que se edita lo termina (renombrar acepta; ruta y busqueda se cierran).
    let foco = con(|e| e.foco.clone()).unwrap_or(Foco::Lista);
    match (&foco, &z) {
        (Foco::Renombrar(_), _) => terminar_renombrar(true),
        (Foco::Etiqueta(_), _) => terminar_etiqueta(true),
        (Foco::Unidad(_), _) => terminar_unidad(true),
        (Foco::Ruta, Zona::Ruta) | (Foco::Buscar, Zona::Buscar) | (Foco::Buscar, Zona::Sug(_)) | (Foco::Nombre, Zona::SelNombre) | (Foco::Nombre, Zona::SelAceptar) => {}
        (Foco::Nombre, _) => {
            con(|e| {
                e.nombre = e.campo.texto.clone();
                e.foco = Foco::Lista;
            });
        }
        (Foco::Ruta, _) => {
            con(|e| {
                e.foco = Foco::Lista;
                e.sug.clear();
            });
        }
        // Clic fuera del buscador: se cierra y se borra lo escrito (salvo al elegir algo de la
        // lista ya filtrada, que es justamente para lo que se busco).
        (Foco::Buscar, z) => {
            let deja = matches!(z, Zona::Fila(..));
            con(|e| {
                e.foco = Foco::Lista;
                e.sug.clear();
                e.sug_sel = None;
                if !deja {
                    e.campo = Campo::default();
                    let ocultos = e.cfg.explorador.ocultos;
                    let p = e.pest();
                    if !p.filtro.is_empty() {
                        p.filtro.clear();
                        filtrar(p, ocultos);
                    }
                }
            });
        }
        _ => {}
    }
    if let Some(l) = lado_de(&z) {
        con(|e| {
            if e.derecha.is_some() {
                e.lado = l;
            }
        });
    }
    match z {
        Zona::SelNombre => {
            con(|e| {
                if e.foco != Foco::Nombre {
                    // Se marca el nombre sin la extension, como en Windows.
                    e.campo = Campo::sin_extension(&e.nombre, false);
                    e.foco = Foco::Nombre;
                    e.cursor_vis = true;
                }
            });
            pintar();
        }
        Zona::SelAceptar => {
            sel_aceptar();
            pintar();
        }
        Zona::SelCancelar => sel_terminar(None),
        Zona::Tab(i) => {
            con(|e| {
                e.activa = i;
                e.lado = 0;
                e.foco = Foco::Lista;
            });
            pintar();
        }
        Zona::TabCerrar(i) => cerrar_pestana(i),
        Zona::TabNueva => {
            let r = con(|e| e.pestanas[e.activa].ruta().to_path_buf()).unwrap_or_else(datos::inicio);
            nueva_pestana(r, true);
        }
        Zona::Min => unsafe {
            if let Some(h) = con(|e| e.hwnd) {
                let _ = ShowWindow(h, SW_MINIMIZE);
            }
        },
        Zona::Max => unsafe {
            if let Some(h) = con(|e| e.hwnd) {
                let _ = ShowWindow(h, if IsZoomed(h).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            }
        },
        Zona::Cerrar => unsafe {
            if let Some(h) = con(|e| e.hwnd) {
                super::devolver_foco();
                let _ = DestroyWindow(h);
            }
        },
        Zona::Atras => historial(-1),
        Zona::Adelante => historial(1),
        Zona::Arriba => subir(),
        Zona::Recargar => cargar_actual(true),
        Zona::Segmento(r) => ir(r),
        Zona::Ruta => editar_ruta(),
        Zona::Sug(i) => abrir_sugerencia(i, ctrl),
        Zona::Buscar => {
            if foco != Foco::Buscar {
                editar_busqueda();
            }
        }
        Zona::Lugar(r) if r.as_os_str() == "vantel:nueva-etiqueta" => nueva_etiqueta(),
        Zona::Lugar(r) => ir(r),
        Zona::Vecina(r) => {
            if r.is_dir() {
                ir(r);
            } else if let Some(d) = r.parent() {
                // Un archivo de al lado: se va a su carpeta y queda marcado.
                ir(d.to_path_buf());
                con(|e| e.pest().reseleccionar = vec![datos::nombre_de(&r)]);
            }
        }
        Zona::Herr(id) => herramientas::accion(id),
        Zona::Chevron(r) => herramientas::menu_subcarpetas(r),
        Zona::Seccion(n) => {
            con(|e| {
                if !e.plegadas.remove(&n) {
                    e.plegadas.insert(n);
                }
            });
            pintar();
        }
        Zona::Papelera => ir(vistas::papelera()),
        Zona::Columna(_, col) => {
            con(|e| {
                if e.col == col {
                    e.asc = !e.asc;
                } else {
                    e.col = col;
                    e.asc = true;
                }
            });
            reordenar();
        }
        Zona::Fila(_, k) => {
            if doble {
                abrir_seleccion(false);
                return;
            }
            con(|e| {
                let p = e.pest();
                let Some(&i) = p.vista.get(k) else { return };
                if shift {
                    let a = p.ancla.unwrap_or(k);
                    let rango: HashSet<usize> = (a.min(k)..=a.max(k)).map(|x| p.vista[x]).collect();
                    if ctrl {
                        p.sel.extend(rango);
                    } else {
                        p.sel = rango;
                    }
                } else if ctrl {
                    if !p.sel.remove(&i) {
                        p.sel.insert(i);
                    }
                    p.ancla = Some(k);
                } else if !p.sel.contains(&i) {
                    // Si ya estaba marcado se deja la seleccion (puede ser el inicio de un arrastre).
                    p.sel = [i].into_iter().collect();
                    p.ancla = Some(k);
                }
                p.foco = Some(k);
                // Modo selector: el archivo marcado pasa al campo del nombre.
                let marcado = p.items.get(i).filter(|x| !x.dir).map(|x| x.nombre.clone());
                e.foco = Foco::Lista;
                if let (Some(_), Some(n)) = (selector(), marcado) {
                    e.nombre = n;
                }
            });
            pintar();
        }
        Zona::Lista(_) => {
            if !ctrl && !shift {
                con(|e| {
                    e.pest().sel.clear();
                    e.foco = Foco::Lista;
                });
            }
            pintar();
        }
    }
}

/// Los iconos que terminaron de leer los hilos.
pub(super) fn poner_iconos(e: &mut Ex) {
    let dc = e.surface.as_ref().map(|s| s.dc.clone());
    for (k, w, h, px, util) in iconos::recoger() {
        e.pedidos.remove(&k);
        let bm = if w > 0 { dc.as_ref().and_then(|dc| crate::render::bitmap_bgra(dc, w, h, &px)) } else { None };
        if bm.is_some() {
            e.recortes.insert(k.clone(), util);
        }
        e.iconos.insert(k, bm);
    }
}

fn punto(lp: LPARAM) -> (f32, f32) {
    ((lp.0 & 0xFFFF) as i16 as f32, ((lp.0 >> 16) & 0xFFFF) as i16 as f32)
}

fn tecla_abajo(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(vk.0 as i32) < 0 }
}

/// Acciones que se hacen al presionar (las demas, al soltar como los botones de Windows).
fn al_presionar(z: &Zona) -> bool {
    matches!(z, Zona::Fila(..) | Zona::Lista(_) | Zona::Tab(_) | Zona::Ruta | Zona::Buscar)
}

pub(super) unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if let Some(r) = crate::lector::responder(hwnd, msg, wp, lp) {
        return r;
    }
    match msg {
        // Sin barra de titulo del sistema: todo el rectangulo es nuestro (dejando el borde al maximizar).
        WM_NCCALCSIZE if wp.0 != 0 => {
            if IsZoomed(hwnd).as_bool() {
                let p = &mut *(lp.0 as *mut NCCALCSIZE_PARAMS);
                let dpi = GetDpiForWindow(hwnd);
                let borde = GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi);
                p.rgrc[0].left += borde;
                p.rgrc[0].right -= borde;
                p.rgrc[0].top += borde;
                p.rgrc[0].bottom -= borde;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut pt);
            let (w, h) = tam(hwnd);
            let d = con(|e| e.dpi).unwrap_or(1.0);
            let (x, y) = (pt.x as f32, pt.y as f32);
            if !IsZoomed(hwnd).as_bool() {
                let b = 6.0 * d;
                let (l, r, t, bo) = (x < b, x >= w - b, y < b, y >= h - b);
                let ht = match (l, r, t, bo) {
                    (true, _, true, _) => HTTOPLEFT,
                    (_, true, true, _) => HTTOPRIGHT,
                    (true, _, _, true) => HTBOTTOMLEFT,
                    (_, true, _, true) => HTBOTTOMRIGHT,
                    (true, _, _, _) => HTLEFT,
                    (_, true, _, _) => HTRIGHT,
                    (_, _, true, _) => HTTOP,
                    (_, _, _, true) => HTBOTTOM,
                    _ => HTNOWHERE,
                };
                if ht != HTNOWHERE {
                    return LRESULT(ht as isize);
                }
            }
            // Mientras se arrastra una pestana, todo es cliente (para seguir el mouse).
            if y < TITULO * d && con(|e| e.arrastre.is_none()).unwrap_or(true) {
                return match zona_en(x, y) {
                    // El boton maximizar como HTMAXBUTTON muestra los disenos de ajuste de Windows 11.
                    Some(Zona::Max) => LRESULT(HTMAXBUTTON as isize),
                    Some(_) => LRESULT(HTCLIENT as isize),
                    None => LRESULT(HTCAPTION as isize),
                };
            }
            LRESULT(HTCLIENT as isize)
        }
        WM_NCMOUSEMOVE => {
            let nuevo = if wp.0 as u32 == HTMAXBUTTON { Some(Zona::Max) } else { None };
            if con(|e| std::mem::replace(&mut e.hover, nuevo.clone()) != nuevo).unwrap_or(false) {
                pintar();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_NCLBUTTONDOWN if wp.0 as u32 == HTMAXBUTTON => LRESULT(0),
        WM_NCLBUTTONUP if wp.0 as u32 == HTMAXBUTTON => {
            let _ = ShowWindow(hwnd, if IsZoomed(hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
            LRESULT(0)
        }
        WM_NCMOUSELEAVE | WM_MOUSELEAVE => {
            if con(|e| e.hover.take().is_some()).unwrap_or(false) {
                pintar();
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_SIZE => {
            con(|e| {
                for lado in 0..2 {
                    if lado == 0 || e.derecha.is_some() {
                        limitar_scroll(e, lado);
                    }
                }
            });
            pintar();
            LRESULT(0)
        }
        WM_DPICHANGED => {
            con(|e| e.dpi = (wp.0 & 0xFFFF) as f32 / 96.0 * crate::aspecto::escala());
            let r = &*(lp.0 as *const RECT);
            let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
            LRESULT(0)
        }
        crate::aspecto::WM_ASPECTO => {
            let cfg = crate::config::cargar();
            let claro = crate::tema::por_id(&cfg.barra.estilo).claro;
            crate::aspecto::marco(hwnd, claro);
            crate::menus_segun_tema(!claro);
            con(|e| {
                // Solo la apariencia: ocultos, densidad y demas se cambian tambien desde esta ventana.
                e.cfg.barra = cfg.barra;
                e.cfg.aspecto = cfg.aspecto;
                e.dpi = crate::aspecto::dpi(hwnd);
                for lado in 0..2 {
                    if lado == 0 || e.derecha.is_some() {
                        limitar_scroll(e, lado);
                    }
                }
            });
            pintar();
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let m = &mut *(lp.0 as *mut MINMAXINFO);
            m.ptMinTrackSize = POINT { x: 640, y: 420 };
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // Al volver a la ventana se recargan las carpetas por si cambiaron por fuera.
            if (wp.0 & 0xFFFF) as u32 == WA_INACTIVE {
                // Clic fuera de la ventana: la ruta o la busqueda que se editaban se sueltan.
                let solto = con(|e| {
                    let s = matches!(e.foco, Foco::Ruta);
                    if s {
                        e.foco = Foco::Lista;
                    }
                    s
                })
                .unwrap_or(false);
                if solto {
                    pintar();
                }
            } else {
                if UNIDADES_PENDIENTES.swap(false, std::sync::atomic::Ordering::Relaxed) {
                    con(|e| e.unidades = datos::unidades());
                    pintar();
                }
                let libre = con(|e| !e.pestanas[e.activa].cargando).unwrap_or(false);
                if libre {
                    cargar_visibles(true);
                }
            }
            LRESULT(0)
        }
        WM_LISTA => {
            recibir_listas();
            LRESULT(0)
        }
        vigia::WM_CARPETA => {
            recargar_cambiadas();
            LRESULT(0)
        }
        iconos::WM_ICONOS => {
            // Pixeles que dejaron los hilos: se crean los bitmaps y se pinta una vez (no por cada uno).
            con(|e| {
                poner_iconos(e);
                animar_con(e.hwnd);
            });
            LRESULT(0)
        }
        WM_UNIDAD => {
            unidad_lista();
            LRESULT(0)
        }
        detalles::WM_HASH => {
            if let Some((r, v)) = detalles::recoger() {
                con(|e| e.hashes = Some((r, Some(v))));
                pintar();
            }
            LRESULT(0)
        }
        // Submenus del menu de Windows que se dibujan solos ("Enviar a", "Abrir con"...).
        WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM if herramientas::MENU_SHELL.with(|c| c.borrow().is_some()) => {
            if let Some(cm) = herramientas::MENU_SHELL.with(|c| c.borrow().clone()) {
                let _ = cm.HandleMenuMsg(msg, wp, lp);
            }
            LRESULT(0)
        }
        WM_TAM => {
            let v: Vec<(PathBuf, u64)> = tamanos().lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
            con(|e| {
                for (p, t) in v {
                    e.calculando.remove(&p);
                    e.tam_carpetas.insert(p, t);
                }
                poner_tamanos(e);
            });
            // Ordenado por tamaño: se acomoda una vez, al terminar, para que la lista no salte.
            if con(|e| e.col == Columna::Tam && e.calculando.is_empty()).unwrap_or(false) {
                reordenar();
            }
            pintar();
            LRESULT(0)
        }
        ops::WM_OP_AVANCE => {
            pintar();
            LRESULT(0)
        }
        ops::WM_OP_LISTA => {
            if wp.0 != 0 {
                avisar(crate::i18n::tr("La operación se canceló o no se pudo completar del todo."), true);
            }
            cargar_visibles(true);
            LRESULT(0)
        }
        comprimir::WM_ZIP => {
            if let Some((texto, marcar)) = comprimir::resultado() {
                if let Some(n) = marcar.as_ref().and_then(|m| m.file_name()).map(|n| n.to_string_lossy().to_string()) {
                    con(|e| e.pest().reseleccionar = vec![n]);
                }
                avisar(texto, wp.0 != 0);
            }
            cargar_visibles(true);
            LRESULT(0)
        }
        WM_TIMER if wp.0 == crate::globo::TIMER => {
            crate::globo::timer(hwnd);
            pintar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_ANIM => {
            let _ = KillTimer(hwnd, TIMER_ANIM);
            pintar();
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_CURSOR => {
            // Avance de la compresion en la barra de avisos.
            if let Some(a) = comprimir::avance() {
                con(|e| e.aviso = Some((crate::i18n::fmt("Trabajando… {} % · Esc para cancelar", &[&((a * 100.0) as u32)]), Instant::now(), false)));
            }
            let editando = con(|e| {
                e.cursor_vis = !e.cursor_vis;
                e.foco != Foco::Lista || renombrado::abierto() || e.aviso.as_ref().map(|a| a.1.elapsed().as_secs() < 7).unwrap_or(false)
            })
            .unwrap_or(false);
            if editando {
                pintar();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if renombrado::abierto() => {
            let (x, y) = punto(lp);
            renombrado::clic(x, y);
            LRESULT(0)
        }
        WM_MOUSEWHEEL if renombrado::abierto() => {
            renombrado::rueda(((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0);
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_RBUTTONUP | WM_RBUTTONDOWN | WM_MOUSEMOVE if renombrado::abierto() => LRESULT(0),
        WM_CHAR if renombrado::abierto() => {
            renombrado::caracter(wp.0 as u32);
            LRESULT(0)
        }
        responder::WM_MARCAR => {
            if lp.0 != 0 {
                marcar_pedido(*Box::from_raw(lp.0 as *mut String));
            }
            LRESULT(0)
        }
        WM_KEYDOWN if renombrado::abierto() => {
            renombrado::tecla(VIRTUAL_KEY(wp.0 as u16), tecla_abajo(VK_CONTROL), tecla_abajo(VK_SHIFT), hwnd);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = punto(lp);
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut tme);
            // Arrastrar una pestana la reordena; si sale de la franja de arriba, se saca a otra ventana.
            if let Some(i) = con(|e| e.arrastre).flatten() {
                let d = con(|e| e.dpi).unwrap_or(1.0);
                if y > (TITULO + BARRA + 30.0) * d || y < -40.0 * d {
                    con(|e| e.arrastre = None);
                    let _ = ReleaseCapture();
                    sacar_pestana(i);
                    return LRESULT(0);
                }
                if let Some(Zona::Tab(j)) | Some(Zona::TabCerrar(j)) = zona_en(x, y) {
                    if j != i {
                        con(|e| {
                            let p = e.pestanas.remove(i);
                            e.pestanas.insert(j, p);
                            e.activa = j;
                            e.arrastre = Some(j);
                        });
                        pintar();
                    }
                }
                return LRESULT(0);
            }
            // Recuadro de seleccion: marca las filas que toca.
            if con(|e| e.marco.is_some()).unwrap_or(false) {
                con(|e| {
                    let Some((lado, x0, y0, _, _, base)) = e.marco.take() else { return };
                    let (l, r) = (x0.min(x), x0.max(x));
                    let (t, b) = (y0.min(y), y0.max(y));
                    let tocadas: Vec<usize> = e
                        .zonas
                        .iter()
                        .filter_map(|(z, q)| match z {
                            Zona::Fila(ld, k) if *ld == lado && q.left < r && q.right > l && q.top < b && q.bottom > t => Some(*k),
                            _ => None,
                        })
                        .collect();
                    let p = e.panel_mut(lado);
                    let mut sel = base.clone();
                    for k in &tocadas {
                        if let Some(&i) = p.vista.get(*k) {
                            sel.insert(i);
                        }
                    }
                    p.sel = sel;
                    if let Some(&k) = tocadas.last() {
                        p.foco = Some(k);
                    }
                    e.marco = Some((lado, x0, y0, x, y, base));
                });
                pintar();
                return LRESULT(0);
            }
            // Fila apretada que se movio unos pixeles: empieza el arrastre de archivos.
            if let Some((lado, _, x0, y0)) = con(|e| e.toma).flatten() {
                if wp.0 & 0x0001 != 0 && ((x as i32 - x0).abs() > 6 || (y as i32 - y0).abs() > 6) {
                    con(|e| e.toma = None);
                    let _ = ReleaseCapture();
                    let sel = con(|e| e.panel(lado).seleccionados()).unwrap_or_default();
                    if !sel.is_empty() {
                        let ef = arrastre::arrastrar(hwnd, &sel);
                        // Si se movio a otro lado, la carpeta cambio.
                        if ef != windows::Win32::System::Ole::DROPEFFECT_NONE {
                            cargar_visibles(true);
                        }
                    }
                    return LRESULT(0);
                }
            }
            let z = match zona_en(x, y) {
                Some(Zona::Lista(_)) => None,
                otra => otra,
            };
            if con(|e| std::mem::replace(&mut e.hover, z.clone()) != z).unwrap_or(false) {
                pintar();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if vista::abierta() => {
            vista::cerrar();
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let (x, y) = punto(lp);
            let _ = SetFocus(hwnd);
            let Some(z) = zona_en(x, y) else { return LRESULT(0) };
            let ctrl = wp.0 & 0x0008 != 0;
            let shift = wp.0 & 0x0004 != 0;
            let doble = msg == WM_LBUTTONDBLCLK;
            if doble && matches!(z, Zona::Tab(_) | Zona::TabNueva) {
                return LRESULT(0);
            }
            match &z {
                Zona::Tab(i) => {
                    con(|e| e.arrastre = Some(*i));
                    let _ = SetCapture(hwnd);
                }
                Zona::Fila(lado, k) if !doble && !ctrl && !shift => {
                    con(|e| e.toma = Some((*lado, *k, x as i32, y as i32)));
                    let _ = SetCapture(hwnd);
                }
                Zona::Lista(lado) if !doble => {
                    let lado = *lado;
                    con(|e| {
                        let base = if ctrl { e.panel(lado).sel.clone() } else { HashSet::new() };
                        e.marco = Some((lado, x, y, x, y, base));
                    });
                    let _ = SetCapture(hwnd);
                }
                _ => {}
            }
            if al_presionar(&z) {
                clic(z, ctrl, shift, doble);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP if con(|e| e.marco.is_some()).unwrap_or(false) => {
            con(|e| e.marco = None);
            let _ = ReleaseCapture();
            pintar();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = punto(lp);
            let toma = con(|e| e.toma.take()).flatten();
            let tenia = con(|e| e.arrastre.take().is_some()).unwrap_or(false);
            if toma.is_some() || tenia {
                let _ = ReleaseCapture();
            }
            // Clic simple (sin arrastre) sobre algo ya marcado entre varios: queda solo ese.
            if let Some((lado, k, _, _)) = toma {
                con(|e| {
                    let p = e.panel_mut(lado);
                    if let Some(&i) = p.vista.get(k) {
                        p.sel = [i].into_iter().collect();
                        p.ancla = Some(k);
                    }
                });
                pintar();
            }
            if let Some(z) = zona_en(x, y) {
                if !al_presionar(&z) {
                    clic(z, false, false, false);
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            // Clic del medio: cierra una pestana o abre una carpeta en una pestana nueva.
            let (x, y) = punto(lp);
            match zona_en(x, y) {
                Some(Zona::Tab(i)) | Some(Zona::TabCerrar(i)) => cerrar_pestana(i),
                Some(Zona::Fila(lado, k)) => {
                    let r = con(|e| {
                        let p = e.panel(lado);
                        p.vista.get(k).and_then(|i| p.items.get(*i)).filter(|x| x.dir).map(|x| x.ruta.clone())
                    })
                    .flatten();
                    if let Some(r) = r {
                        nueva_pestana(r, false);
                    }
                }
                Some(Zona::Lugar(r)) | Some(Zona::Segmento(r)) => nueva_pestana(r, false),
                _ => {}
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = punto(lp);
            let z = zona_en(x, y);
            if let Some(l) = z.as_ref().and_then(lado_de) {
                con(|e| {
                    if e.derecha.is_some() {
                        e.lado = l;
                    }
                });
            }
            let sobre = match z {
                Some(Zona::Tab(i) | Zona::TabCerrar(i)) => {
                    let mut pt = POINT { x: x as i32, y: y as i32 };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    herramientas::menu_pestana(pt.x, pt.y, i);
                    return LRESULT(0);
                }
                Some(Zona::Herr(0..=13)) => {
                    let mut pt = POINT { x: x as i32, y: y as i32 };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    herramientas::menu_barra(pt.x, pt.y);
                    return LRESULT(0);
                }
                Some(Zona::Fila(_, k)) => {
                    // Clic derecho sobre algo no marcado lo marca solo a el.
                    con(|e| {
                        let p = e.pest();
                        let Some(&i) = p.vista.get(k) else { return };
                        if !p.sel.contains(&i) {
                            p.sel = [i].into_iter().collect();
                            p.ancla = Some(k);
                        }
                        p.foco = Some(k);
                    });
                    pintar();
                    true
                }
                Some(Zona::Sug(i)) if i != usize::MAX => {
                    let mut pt = POINT { x: x as i32, y: y as i32 };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    menu_sugerencia(hwnd, pt, i);
                    return LRESULT(0);
                }
                Some(Zona::Lugar(r)) if r.to_string_lossy().starts_with("vantel:etiqueta:") => {
                    let i: usize = r.to_string_lossy()["vantel:etiqueta:".len()..].parse().unwrap_or(0);
                    let mut pt = POINT { x: x as i32, y: y as i32 };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    menu_etiqueta(hwnd, pt, i);
                    return LRESULT(0);
                }
                Some(Zona::Lugar(r)) if es_unidad(&r) => {
                    let mut pt = POINT { x: x as i32, y: y as i32 };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    menu_unidad(hwnd, pt, r);
                    return LRESULT(0);
                }
                Some(Zona::Lugar(r)) if biblioteca::es_favorito(&r) => {
                    let mut pt = POINT { x: x as i32, y: y as i32 };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    menu_fijado(hwnd, pt, r);
                    return LRESULT(0);
                }
                // Carpetas del panel y de «Este equipo» (Escritorio, Descargas...): mismo menu que
                // una unidad, sin cambiar etiqueta.
                Some(Zona::Lugar(r)) if r.is_dir() => {
                    let mut pt = POINT { x: x as i32, y: y as i32 };
                    let _ = ClientToScreen(hwnd, &mut pt);
                    menu_unidad(hwnd, pt, r);
                    return LRESULT(0);
                }
                Some(Zona::Lista(_)) => {
                    con(|e| e.pest().sel.clear());
                    pintar();
                    false
                }
                _ => return LRESULT(0),
            };
            let mut pt = POINT { x: x as i32, y: y as i32 };
            let _ = ClientToScreen(hwnd, &mut pt);
            menu_contextual(pt.x, pt.y, sobre);
            LRESULT(0)
        }
        WM_XBUTTONUP => {
            // Botones laterales del mouse: atras y adelante.
            historial(if (wp.0 >> 16) & 0xFFFF == 1 { -1 } else { 1 });
            LRESULT(1)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32 / 120.0;
            // Ctrl + rueda: tamano de los iconos.
            if wp.0 & 0x0008 != 0 || tecla_abajo(VK_CONTROL) {
                herramientas::zoom(delta);
                return LRESULT(0);
            }
            // La rueda mueve el panel que esta bajo el mouse.
            let mut pt = POINT { x: (lp.0 & 0xFFFF) as i16 as i32, y: ((lp.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut pt);
            // Sobre el panel lateral, lo desplaza a el.
            let d = con(|e| e.dpi).unwrap_or(1.0);
            if (pt.x as f32) < LATERAL * d && (pt.y as f32) > (TITULO + BARRA) * d {
                con(|e| {
                    let (_, h) = tam(e.hwnd);
                    let visible = h - (TITULO + BARRA) * e.dpi;
                    let max = (dibujo::LAT_ALTO.with(|a| a.get()) - visible).max(0.0);
                    e.lat_scroll = (e.lat_scroll - delta * 60.0 * e.dpi).clamp(0.0, max);
                });
                pintar();
                return LRESULT(0);
            }
            let lado = match zona_en(pt.x as f32, pt.y as f32).as_ref().and_then(lado_de) {
                Some(l) => l,
                None => con(|e| e.lado).unwrap_or(0),
            };
            con(|e| {
                let paso = if e.iconos_grandes() { alto_linea(e) } else { alto_fila(e) * 3.0 };
                let p = e.panel_mut(lado);
                p.scroll_obj -= delta * paso;
                limitar_scroll(e, lado);
                animar_con(e.hwnd);
            });
            LRESULT(0)
        }
        WM_CHAR => {
            let c = wp.0 as u32;
            let foco = con(|e| e.foco.clone()).unwrap_or(Foco::Lista);
            match foco {
                Foco::Lista => {
                    // El espacio de la vista previa no cuenta como letra (salvo en medio de un nombre).
                    let escribiendo = con(|e| !e.salto.0.is_empty() && e.salto.1.elapsed().as_millis() <= 900).unwrap_or(false);
                    if c == 32 && !escribiendo {
                        return LRESULT(0);
                    }
                    if let Some(ch) = char::from_u32(c).filter(|ch| !ch.is_control()) {
                        saltar(ch);
                    }
                }
                Foco::Buscar => {
                    if c >= 32 || c == 8 || c == 127 {
                        con(|e| {
                            e.campo.caracter(c);
                            e.cursor_vis = true;
                        });
                        aplicar_busqueda();
                    }
                }
                _ => {
                    if c >= 32 || c == 8 || c == 127 {
                        con(|e| {
                            e.campo.caracter(c);
                            e.cursor_vis = true;
                        });
                        pintar();
                    }
                }
            }
            LRESULT(0)
        }
        WM_SYSKEYDOWN => {
            match VIRTUAL_KEY(wp.0 as u16) {
                VK_LEFT => historial(-1),
                VK_RIGHT => historial(1),
                VK_UP => subir(),
                VK_D => editar_ruta(),
                VK_P => herramientas::alternar_detalles(),
                VK_RETURN => {
                    let (h, dir, sel) = seleccion_actual();
                    ops::propiedades(h, sel.first().unwrap_or(&dir));
                }
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = VIRTUAL_KEY(wp.0 as u16);
            // Con la vista previa abierta, las teclas son suyas.
            if vista::abierta() {
                if !vista::tecla(vk) {
                    vista::cerrar();
                }
                return LRESULT(0);
            }
            let ctrl = tecla_abajo(VK_CONTROL);
            let shift = tecla_abajo(VK_SHIFT);
            let foco = con(|e| e.foco.clone()).unwrap_or(Foco::Lista);
            // Atajos que valen siempre.
            match vk {
                VK_T if ctrl && shift => {
                    reabrir_pestana();
                    return LRESULT(0);
                }
                VK_T if ctrl => {
                    let r = con(|e| e.pest_ref().ruta().to_path_buf()).unwrap_or_else(datos::inicio);
                    nueva_pestana(r, true);
                    return LRESULT(0);
                }
                VK_W if ctrl => {
                    let a = con(|e| e.activa).unwrap_or(0);
                    cerrar_pestana(a);
                    return LRESULT(0);
                }
                VK_TAB if ctrl => {
                    con(|e| {
                        let n = e.pestanas.len() as i32;
                        e.activa = ((e.activa as i32 + if shift { -1 } else { 1 }).rem_euclid(n)) as usize;
                        e.lado = 0;
                        e.foco = Foco::Lista;
                    });
                    pintar();
                    return LRESULT(0);
                }
                // Tab (sin Ctrl) en la lista pasa al otro panel.
                VK_TAB if foco == Foco::Lista => {
                    con(|e| {
                        if e.derecha.is_some() {
                            e.lado = 1 - e.lado;
                        }
                    });
                    pintar();
                    return LRESULT(0);
                }
                VK_L if ctrl => {
                    editar_ruta();
                    return LRESULT(0);
                }
                VK_F1 => {
                    menu_comandos();
                    return LRESULT(0);
                }
                VK_F if ctrl => {
                    editar_busqueda();
                    return LRESULT(0);
                }
                VK_F3 => {
                    editar_busqueda();
                    return LRESULT(0);
                }
                VK_F5 if shift && foco == Foco::Lista => {
                    al_otro_panel(false);
                    return LRESULT(0);
                }
                VK_F6 if shift && foco == Foco::Lista => {
                    al_otro_panel(true);
                    return LRESULT(0);
                }
                VK_F5 => {
                    // Los tamaños de carpeta tambien se miden de nuevo.
                    con(|e| e.tam_carpetas.clear());
                    cargar_actual(true);
                    return LRESULT(0);
                }
                // Ctrl+Shift+2 detalles, Ctrl+Shift+6 iconos (como en el Explorador de Windows).
                VK_3 if ctrl && shift => {
                    herramientas::ver_columnas();
                    return LRESULT(0);
                }
                VK_2 | VK_6 if ctrl && shift => {
                    con(|e| e.cfg.explorador.columnas = false);
                    let quiere = vk == VK_6;
                    pintar();
                    if con(|e| e.iconos_grandes() != quiere).unwrap_or(false) {
                        alternar_vista();
                    }
                    return LRESULT(0);
                }
                VK_U if ctrl && shift => {
                    alternar_doble();
                    return LRESULT(0);
                }
                _ => {}
            }
            // Campos de texto.
            if foco != Foco::Lista {
                match vk {
                    VK_ESCAPE => {
                        if foco == Foco::Buscar {
                            con(|e| e.campo = Campo::default());
                            aplicar_busqueda();
                            con(|e| e.foco = Foco::Lista);
                            pintar();
                        } else if matches!(foco, Foco::Renombrar(_)) {
                            terminar_renombrar(false);
                        } else if matches!(foco, Foco::Etiqueta(_)) {
                            terminar_etiqueta(false);
                        } else if matches!(foco, Foco::Unidad(_)) {
                            terminar_unidad(false);
                        } else {
                            con(|e| e.foco = Foco::Lista);
                            pintar();
                        }
                    }
                    VK_RETURN => match foco {
                        Foco::Ruta => aceptar_ruta(),
                        Foco::Nombre => {
                            sel_aceptar();
                            pintar();
                        }
                        Foco::Buscar if con(|e| e.sug_sel.is_some()).unwrap_or(false) => {
                            let i = con(|e| e.sug_sel).flatten().unwrap_or(0);
                            abrir_sugerencia(i, ctrl);
                        }
                        // Enter en el buscador: buscar en todas partes (con el indice).
                        Foco::Buscar if con(|e| !e.campo.texto.trim().is_empty()).unwrap_or(false) => {
                            let t = con(|e| {
                                let t = e.campo.texto.trim().to_string();
                                e.campo = Campo::default();
                                t
                            })
                            .unwrap_or_default();
                            aplicar_busqueda();
                            ir(vistas::busqueda(&t));
                        }
                        Foco::Renombrar(_) => terminar_renombrar(true),
                        Foco::Etiqueta(_) => terminar_etiqueta(true),
                        Foco::Unidad(_) => terminar_unidad(true),
                        _ => {
                            con(|e| e.foco = Foco::Lista);
                            pintar();
                        }
                    },
                    VK_DOWN | VK_UP if foco == Foco::Buscar && con(|e| !e.sug.is_empty()).unwrap_or(false) => {
                        con(|e| {
                            let n = e.sug.len();
                            e.sug_sel = Some(match (e.sug_sel, vk == VK_DOWN) {
                                (None, true) => 0,
                                (None, false) => n - 1,
                                (Some(i), true) => (i + 1) % n,
                                (Some(i), false) => (i + n - 1) % n,
                            });
                        });
                        pintar();
                    }
                    VK_DOWN if foco == Foco::Buscar => {
                        con(|e| e.foco = Foco::Lista);
                        mover_foco(0, false, false);
                    }
                    _ => {
                        let (atendida, cambio) = con(|e| {
                            e.cursor_vis = true;
                            e.campo.tecla(vk, ctrl, shift, hwnd)
                        })
                        .unwrap_or((false, false));
                        if cambio && foco == Foco::Buscar {
                            aplicar_busqueda();
                        } else if atendida {
                            pintar();
                        }
                    }
                }
                return LRESULT(0);
            }
            // Lista.
            match vk {
                VK_UP => flecha(true, false, shift, ctrl),
                VK_DOWN => flecha(true, true, shift, ctrl),
                VK_LEFT => flecha(false, false, shift, ctrl),
                VK_RIGHT => flecha(false, true, shift, ctrl),
                VK_PRIOR => mover_foco(-100, shift, ctrl),
                VK_NEXT => mover_foco(100, shift, ctrl),
                VK_HOME => mover_foco(i32::MIN, shift, ctrl),
                VK_END => mover_foco(i32::MAX, shift, ctrl),
                // Espacio (sin letras escritas antes) abre la vista previa.
                VK_SPACE if !ctrl && con(|e| e.salto.0.is_empty() || e.salto.1.elapsed().as_millis() > 900).unwrap_or(true) => {
                    vista::mostrar();
                }
                VK_SPACE if ctrl => {
                    con(|e| {
                        let p = e.pest();
                        if let Some(i) = p.foco.and_then(|f| p.vista.get(f).copied()) {
                            if !p.sel.remove(&i) {
                                p.sel.insert(i);
                            }
                        }
                    });
                    pintar();
                }
                VK_RETURN => abrir_seleccion(ctrl),
                VK_BACK => historial(-1),
                VK_F2 => empezar_renombrar(),
                VK_Z if ctrl && shift => deshacer_rehacer(false),
                VK_Z if ctrl => deshacer_rehacer(true),
                VK_Y if ctrl => deshacer_rehacer(false),
                VK_DELETE => borrar(shift),
                VK_A if ctrl => seleccionar_todo(),
                VK_C if ctrl && shift => {
                    let (_, _, sel) = seleccion_actual();
                    ops::texto_poner(&sel.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join("\r\n"));
                    avisar(crate::i18n::tr("Ruta copiada"), false);
                }
                VK_C if ctrl => copiar(false),
                VK_X if ctrl => copiar(true),
                VK_V if ctrl => pegar(),
                VK_D if ctrl => {
                    let (h, _, sel) = seleccion_actual();
                    ops::lanzar(h, Tipo::Duplicar, sel, None);
                }
                VK_N if ctrl && shift => crear_carpeta(),
                VK_ESCAPE if comprimir::avance().is_some() => comprimir::cancelar(),
                VK_ESCAPE => {
                    con(|e| e.pest().sel.clear());
                    pintar();
                }
                VK_APPS => {
                    let r = con(|e| {
                        let lado = e.lado;
                        let p = e.pest_ref();
                        p.foco.map(|f| {
                            let c = celda(e, lado, f);
                            (c.left + 40.0, c.bottom, !p.sel.is_empty())
                        })
                    })
                    .flatten();
                    if let Some((x, y, sobre)) = r {
                        let mut pt = POINT { x: x as i32, y: y as i32 };
                        let _ = ClientToScreen(hwnd, &mut pt);
                        menu_contextual(pt.x, pt.y, sobre);
                    }
                }
                _ => return DefWindowProcW(hwnd, msg, wp, lp),
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            super::devolver_foco();
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_DESTROY => {
            extras::guardar_sesion();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Menu de un favorito fijado del panel lateral: subir, bajar o quitar.
fn menu_fijado(hwnd: HWND, pt: POINT, ruta: PathBuf) {
    let tr = crate::i18n::tr;
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, 1, &HSTRING::from(tr("Subir")));
        let _ = AppendMenuW(m, MF_STRING, 2, &HSTRING::from(tr("Bajar")));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        // Icono (100..) y color (200..) propios.
        if let Ok(mi) = CreatePopupMenu() {
            let _ = AppendMenuW(mi, MF_STRING, 100, &HSTRING::from(tr("Predeterminado")));
            let _ = AppendMenuW(mi, MF_SEPARATOR, 0, PCWSTR::null());
            for (k, (n, _)) in biblioteca::ICONOS_ANCLADO.iter().enumerate() {
                let _ = AppendMenuW(mi, MF_STRING, 101 + k, &HSTRING::from(tr(n)));
            }
            let _ = AppendMenuW(m, MF_POPUP, mi.0 as usize, &HSTRING::from(tr("Cambiar icono")));
        }
        if let Ok(mc) = CreatePopupMenu() {
            let _ = AppendMenuW(mc, MF_STRING, 200, &HSTRING::from(tr("Predeterminado")));
            let _ = AppendMenuW(mc, MF_SEPARATOR, 0, PCWSTR::null());
            for (k, (n, _)) in biblioteca::PALETA.iter().enumerate() {
                let _ = AppendMenuW(mc, MF_STRING, 201 + k, &HSTRING::from(format!("●  {}", tr(n))));
            }
            let _ = AppendMenuW(m, MF_POPUP, mc.0 as usize, &HSTRING::from(tr("Cambiar color")));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_STRING, 3, &HSTRING::from(tr("Quitar de favoritos")));
        let r = BOOL(crate::menu::seguir_con(m, pt.x, pt.y, hwnd, &[], false) as i32);
        let _ = DestroyMenu(m);
        match r.0 {
            100 => biblioteca::poner_estilo(&ruta, Some(0), None),
            k @ 101..=199 => {
                if let Some((_, ch)) = biblioteca::ICONOS_ANCLADO.get(k as usize - 101) {
                    biblioteca::poner_estilo(&ruta, Some(*ch as u32), None);
                }
            }
            200 => biblioteca::poner_estilo(&ruta, None, Some(0)),
            k @ 201..=299 => {
                if let Some((_, c)) = biblioteca::PALETA.get(k as usize - 201) {
                    biblioteca::poner_estilo(&ruta, None, Some(*c));
                }
            }
            1 => biblioteca::mover_favorito(&ruta, true),
            2 => biblioteca::mover_favorito(&ruta, false),
            3 => {
                biblioteca::alternar_favorito(&ruta);
            }
            _ => return,
        }
    }
    refrescar_biblioteca();
    pintar();
}

/// Raiz de una unidad ("C:\\").
fn es_unidad(r: &Path) -> bool {
    let s = r.to_string_lossy();
    s.len() <= 3 && s.as_bytes().get(1) == Some(&b':') && r.parent().is_none()
}

/// Etiqueta actual de una unidad (vacia si no tiene).
fn etiqueta_unidad(r: &Path) -> String {
    let mut nombre = [0u16; 261];
    let raiz = HSTRING::from(r.as_os_str());
    unsafe {
        if windows::Win32::Storage::FileSystem::GetVolumeInformationW(&raiz, Some(&mut nombre), None, None, None, None).is_ok() {
            let n = nombre.iter().position(|&c| c == 0).unwrap_or(0);
            return String::from_utf16_lossy(&nombre[..n]);
        }
    }
    String::new()
}

/// Menu de una unidad o de una carpeta del panel lateral y de «Este equipo».
fn menu_unidad(hwnd: HWND, pt: POINT, ruta: PathBuf) {
    let tr = crate::i18n::tr;
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, 1, &HSTRING::from(tr("Abrir")));
        let _ = AppendMenuW(m, MF_STRING, 2, &HSTRING::from(tr("Abrir en una pestaña nueva")));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        if es_unidad(&ruta) {
            let _ = AppendMenuW(m, MF_STRING, 3, &HSTRING::from(tr("Cambiar etiqueta")));
        }
        let _ = AppendMenuW(m, MF_STRING, 4, &HSTRING::from(tr("Copiar ruta")));
        let _ = AppendMenuW(m, MF_STRING, 8, &HSTRING::from(tr("Ver uso del espacio")));
        let _ = AppendMenuW(m, MF_STRING, 9, &HSTRING::from(tr("Buscar duplicados")));
        let fav = biblioteca::es_favorito(&ruta);
        let _ = AppendMenuW(m, MF_STRING, 5, &HSTRING::from(tr(if fav { "Quitar de favoritos" } else { "Agregar a favoritos" })));
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_STRING, 6, &HSTRING::from(tr("Mostrar más opciones")));
        let _ = AppendMenuW(m, MF_STRING, 7, &HSTRING::from(tr("Propiedades")));
        let r = BOOL(crate::menu::seguir_con(m, pt.x, pt.y, hwnd, &[], false) as i32);
        let _ = DestroyMenu(m);
        match r.0 {
            1 => ir(ruta),
            2 => nueva_pestana(ruta, true),
            3 => {
                let n = etiqueta_unidad(&ruta);
                con(|e| {
                    e.campo = Campo::con(&n);
                    e.foco = Foco::Unidad(ruta);
                    e.cursor_vis = true;
                });
                pintar();
            }
            4 => {
                ops::texto_poner(&ruta.to_string_lossy());
                avisar(tr("Ruta copiada"), false);
            }
            5 => {
                biblioteca::alternar_favorito(&ruta);
                refrescar_biblioteca();
                pintar();
            }
            6 => herramientas::menu_windows(pt.x, pt.y, vec![ruta]),
            7 => ops::propiedades(hwnd, &ruta),
            8 => crate::espacio::abrir(&ruta, false),
            9 => crate::espacio::abrir(&ruta, true),
            _ => {}
        }
    }
}

/// Termina el cambio de etiqueta de una unidad. Si Windows pide permisos (unidades fijas), lo
/// reintenta elevado con `label`, que muestra el aviso de UAC.
fn terminar_unidad(aceptar: bool) {
    let Some((r, t)) = con(|e| {
        let Foco::Unidad(r) = e.foco.clone() else { return None };
        e.foco = Foco::Lista;
        Some((r, e.campo.texto.trim().to_string()))
    })
    .flatten() else {
        return;
    };
    pintar();
    if !aceptar || t == etiqueta_unidad(&r) {
        return;
    }
    if t.chars().any(|c| "\\/:*?\"<>|".contains(c)) || t.chars().count() > 32 {
        avisar(crate::i18n::tr("La etiqueta no puede pasar de 32 caracteres ni tener \\ / : * ? \" < > |"), true);
        return;
    }
    // Windows puede tardar varios segundos (discos USB que despiertan): se hace en otro hilo y
    // mientras tanto la unidad muestra «cambiando…» con una barra en movimiento.
    let Some(hwnd) = con(|e| {
        e.unidad_cambiando = Some((r.clone(), t.clone()));
        e.hwnd
    }) else {
        return;
    };
    pintar();
    let h = hwnd.0 as isize;
    std::thread::spawn(move || {
        let raiz = HSTRING::from(r.as_os_str());
        let nombre = HSTRING::from(t.as_str());
        let ok = unsafe { windows::Win32::Storage::FileSystem::SetVolumeLabelW(&raiz, &nombre).is_ok() };
        if let Ok(mut g) = UNIDAD_LISTA.lock() {
            *g = Some((r, t, ok));
        }
        unsafe {
            let _ = PostMessageW(HWND(h as *mut _), WM_UNIDAD, WPARAM(0), LPARAM(0));
        }
    });
}

static UNIDAD_LISTA: std::sync::Mutex<Option<(PathBuf, String, bool)>> = std::sync::Mutex::new(None);

/// Llega cuando Windows termino de cambiar (o no) la etiqueta de una unidad.
fn unidad_lista() {
    let Some((r, t, ok)) = UNIDAD_LISTA.lock().ok().and_then(|mut g| g.take()) else { return };
    con(|e| e.unidad_cambiando = None);
    if !ok && t.is_empty() {
        avisar(crate::i18n::tr("Windows no dejó quitar la etiqueta de esta unidad."), true);
        return;
    }
    if !ok {
        let letra: String = r.to_string_lossy().chars().take(2).collect();
        // label.exe directo (sin cmd) para que el texto no se interprete como comandos.
        let args = HSTRING::from(format!("{letra} {t}"));
        unsafe {
            windows::Win32::UI::Shell::ShellExecuteW(None, windows::core::w!("runas"), windows::core::w!("label.exe"), &args, None, SW_HIDE);
        }
    }
    if ok {
        con(|e| e.unidades = datos::unidades());
        avisar(crate::i18n::fmt("La unidad ahora se llama «{}»", &[&t]), false);
    } else {
        pintar();
        // Tras el aviso de UAC la ventana vuelve a activarse: ahi se rehace la lista.
        UNIDADES_PENDIENTES.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

static UNIDADES_PENDIENTES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Menu de una etiqueta del panel lateral.
fn menu_etiqueta(hwnd: HWND, pt: POINT, i: usize) {
    let tr = crate::i18n::tr;
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, 1, &HSTRING::from(tr("Abrir")));
        let _ = AppendMenuW(m, MF_STRING, 2, &HSTRING::from(tr("Cambiar nombre")));
        if let Ok(mc) = CreatePopupMenu() {
            for (k, (n, _)) in biblioteca::PALETA.iter().enumerate() {
                let _ = AppendMenuW(mc, MF_STRING, 100 + k, &HSTRING::from(format!("●  {}", tr(n))));
            }
            let _ = AppendMenuW(m, MF_POPUP, mc.0 as usize, &HSTRING::from(tr("Cambiar color")));
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_STRING, 4, &HSTRING::from(tr("Nueva etiqueta")));
        let _ = AppendMenuW(m, MF_STRING, 3, &HSTRING::from(tr("Borrar etiqueta")));
        let r = BOOL(crate::menu::seguir_con(m, pt.x, pt.y, hwnd, &[], false) as i32);
        let _ = DestroyMenu(m);
        match r.0 {
            1 => ir(vistas::etiqueta(i)),
            2 => empezar_etiqueta(i),
            3 => {
                let n = con(|e| e.nombres_etiquetas.get(i).cloned().unwrap_or_default()).unwrap_or_default();
                let cuantos = biblioteca::con_etiqueta(i as u8).len();
                let txt = crate::i18n::fmt("¿Borrar la etiqueta «{}»? Se quitará de {} elementos (los archivos no se tocan).", &[&n, &cuantos.to_string()]);
                if MessageBoxW(hwnd, &HSTRING::from(txt), &HSTRING::from(tr("Borrar etiqueta")), MB_YESNO | MB_ICONQUESTION) == IDYES {
                    biblioteca::borrar_etiqueta(i);
                    refrescar_biblioteca();
                    if con(|e| e.pest_ref().ruta() == vistas::etiqueta(i)).unwrap_or(false) {
                        ir(vistas::equipo());
                    }
                    pintar();
                }
            }
            4 => nueva_etiqueta(),
            k @ 100..=199 => {
                if let Some((_, c)) = biblioteca::PALETA.get(k as usize - 100) {
                    biblioteca::color_etiqueta(i, *c);
                    refrescar_biblioteca();
                    pintar();
                }
            }
            _ => {}
        }
    }
}

/// Todos los comandos del explorador con su atajo, para encontrarlos y aprenderlos (F1).
pub(super) fn menu_comandos() {
    let tr = crate::i18n::tr;
    let Some((hwnd, r)) = con(|e| {
        let r = e.zonas.iter().find(|z| z.0 == Zona::Herr(22)).map(|z| z.1);
        (e.hwnd, r)
    }) else {
        return;
    };
    let mut pt = r.map(|r| POINT { x: r.left as i32, y: r.bottom as i32 + 4 }).unwrap_or_default();
    unsafe {
        let _ = ClientToScreen(hwnd, &mut pt);
        let Ok(m) = CreatePopupMenu() else { return };
        let grupos: &[(&str, &[(usize, &str, &str)])] = &[
            (crate::i18n::tr("Pestañas y ventanas"), &[(1, crate::i18n::tr("Nueva pestaña"), "Ctrl+T"), (2, crate::i18n::tr("Cerrar pestaña"), "Ctrl+W"), (3, crate::i18n::tr("Pestaña siguiente"), "Ctrl+Tab"), (4, crate::i18n::tr("Nueva ventana"), ""), (5, crate::i18n::tr("Doble panel"), "Ctrl+Shift+U"), (6, crate::i18n::tr("Reabrir la pestaña cerrada"), "Ctrl+Shift+T"), (7, crate::i18n::tr("Cerrar las demás pestañas"), "")]),
            (crate::i18n::tr("Ir a"), &[(10, crate::i18n::tr("Escribir una ruta"), "Ctrl+L"), (11, crate::i18n::tr("Buscar"), "Ctrl+F"), (12, crate::i18n::tr("Atrás"), "Alt+←"), (13, crate::i18n::tr("Adelante"), "Alt+→"), (14, crate::i18n::tr("Subir una carpeta"), "Alt+↑"), (15, crate::i18n::tr("Este equipo"), ""), (16, crate::i18n::tr("Recargar"), "F5")]),
            (crate::i18n::tr("Archivos"), &[(20, crate::i18n::tr("Nueva carpeta"), "Ctrl+Shift+N"), (21, crate::i18n::tr("Nuevo…"), ""), (22, crate::i18n::tr("Copiar"), "Ctrl+C"), (23, crate::i18n::tr("Cortar"), "Ctrl+X"), (24, crate::i18n::tr("Pegar"), "Ctrl+V"), (25, crate::i18n::tr("Duplicar"), "Ctrl+D"), (26, crate::i18n::tr("Cambiar nombre"), "F2"), (27, crate::i18n::tr("Mover a la papelera"), "Supr"), (28, crate::i18n::tr("Borrar para siempre"), "Shift+Supr"), (29, crate::i18n::tr("Deshacer"), "Ctrl+Z"), (30, crate::i18n::tr("Seleccionar todo"), "Ctrl+A"), (31, crate::i18n::tr("Copiar la ruta"), "Ctrl+Shift+C"), (32, crate::i18n::tr("Propiedades"), "Alt+Intro"), (33, crate::i18n::tr("Vista previa"), "Espacio"), (34, crate::i18n::tr("Carpeta nueva con la selección"), ""), (35, crate::i18n::tr("Pegar como acceso directo"), "")]),
            (crate::i18n::tr("Ver"), &[(40, crate::i18n::tr("Vista de iconos"), "Ctrl+Shift+6"), (41, crate::i18n::tr("Vista de detalles"), "Ctrl+Shift+2"), (42, crate::i18n::tr("Panel de detalles"), "Alt+P"), (43, crate::i18n::tr("Ordenar por…"), "")]),
            (crate::i18n::tr("Herramientas"), &[(50, crate::i18n::tr("Ver uso del espacio"), ""), (51, crate::i18n::tr("Buscar duplicados"), ""), (52, crate::i18n::tr("Abrir una terminal aquí"), ""), (54, crate::i18n::tr("Terminal como administrador"), ""), (53, crate::i18n::tr("Nueva etiqueta"), "")]),
        ];
        for (titulo, items) in grupos {
            if let Ok(sub) = CreatePopupMenu() {
                for (id, n, atajo) in items.iter() {
                    let t = if atajo.is_empty() { tr(n).to_string() } else { format!("{}\t{}", tr(n), atajo) };
                    let _ = AppendMenuW(sub, MF_STRING, *id, &HSTRING::from(t));
                }
                let _ = AppendMenuW(m, MF_POPUP, sub.0 as usize, &HSTRING::from(tr(titulo)));
            }
        }
        let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(m, MF_STRING, 90, &HSTRING::from(tr("Consejos para usar el explorador")));
        let r = BOOL(crate::menu::seguir_con(m, pt.x, pt.y, hwnd, &[], false) as i32);
        let _ = DestroyMenu(m);
        let (_, dir, sel) = seleccion_actual();
        let ruta = sel.first().filter(|p| p.is_dir()).cloned().unwrap_or(dir.clone());
        match r.0 {
            1 => nueva_pestana(dir, true),
            2 => {
                let a = con(|e| e.activa).unwrap_or(0);
                cerrar_pestana(a);
            }
            3 => {
                con(|e| e.activa = (e.activa + 1) % e.pestanas.len().max(1));
                pintar();
            }
            4 => {
                crate::asociaciones::lanzar("--explorador", &[dir.as_os_str()]);
            }
            5 => alternar_doble(),
            6 => reabrir_pestana(),
            7 => cerrar_otras(),
            34 => carpeta_con_seleccion(),
            35 => pegar_accesos(),
            54 => herramientas::terminal_admin(&dir),
            10 => editar_ruta(),
            11 => editar_busqueda(),
            12 => historial(-1),
            13 => historial(1),
            14 => subir(),
            15 => ir(vistas::equipo()),
            16 => cargar_actual(true),
            20 => crear_carpeta(),
            21 => herramientas::accion(0),
            22 => copiar(false),
            23 => copiar(true),
            24 => pegar(),
            25 => ops::lanzar(hwnd, Tipo::Duplicar, sel, None),
            26 => empezar_renombrar(),
            27 => borrar(false),
            28 => borrar(true),
            29 => deshacer_rehacer(true),
            30 => seleccionar_todo(),
            31 => {
                ops::texto_poner(&sel.iter().map(|p| format!("\"{}\"", p.display())).collect::<Vec<_>>().join("\r\n"));
                avisar(tr("Ruta copiada"), false);
            }
            32 => ops::propiedades(hwnd, sel.first().unwrap_or(&dir)),
            33 => vista::mostrar(),
            40 | 41 => {
                if con(|e| e.iconos_grandes() != (r.0 == 40)).unwrap_or(false) {
                    alternar_vista();
                }
            }
            42 => herramientas::alternar_detalles(),
            43 => herramientas::accion(10),
            50 => crate::espacio::abrir(&ruta, false),
            51 => crate::espacio::abrir(&ruta, true),
            52 => herramientas::accion(21),
            53 => nueva_etiqueta(),
            90 => {
                let txt = tr("• Escribe en el buscador (Ctrl+F) para filtrar la carpeta y ver archivos de todo el equipo. Clic derecho en un resultado: ir a su ubicación.\n\n• Arrastra carpetas al panel lateral para dejarlas en Favoritos.\n\n• Etiquetas: clic derecho en un archivo → Etiquetas. En el panel lateral puedes crear, renombrar, cambiar el color o borrar etiquetas.\n\n• Clic derecho en una unidad o carpeta → «Ver uso del espacio» muestra qué ocupa más, y «Buscar duplicados» encuentra copias.\n\n• Doble panel (Ctrl+Shift+U) para copiar o mover entre dos carpetas con Shift+F5 / Shift+F6.\n\n• Espacio abre una vista previa rápida del archivo marcado.");
                MessageBoxW(hwnd, &HSTRING::from(txt), &HSTRING::from(tr("Consejos")), MB_OK | MB_ICONINFORMATION);
            }
            _ => {}
        }
    }
}

/// Menu de una sugerencia del buscador: abrir, ir a su ubicacion o copiar la ruta.
fn menu_sugerencia(hwnd: HWND, pt: POINT, i: usize) {
    let tr = crate::i18n::tr;
    let Some(s) = con(|e| e.sug.get(i).cloned()).flatten() else { return };
    let es_ruta = matches!(s.clase, crate::indice::Clase::Archivo | crate::indice::Clase::Carpeta | crate::indice::Clase::App) && !s.ruta.starts_with("vantel:") && !s.ruta.starts_with("shell:");
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, 1, &HSTRING::from(tr("Abrir")));
        if es_ruta {
            let _ = AppendMenuW(m, MF_STRING, 2, &HSTRING::from(tr("Abrir la ubicación del archivo")));
            let _ = AppendMenuW(m, MF_STRING, 3, &HSTRING::from(tr("Copiar la ruta")));
        }
        let r = BOOL(crate::menu::seguir_con(m, pt.x, pt.y, hwnd, &[], false) as i32);
        let _ = DestroyMenu(m);
        match r.0 {
            1 => abrir_sugerencia(i, false),
            2 if s.clase == crate::indice::Clase::App => {
                con(|e| {
                    e.sug.clear();
                    e.foco = Foco::Lista;
                });
                let r = PathBuf::from(&s.ruta);
                if let Some(p) = r.parent() {
                    let nombre = datos::nombre_de(&r);
                    ir(p.to_path_buf());
                    con(|e| e.pest().reseleccionar = vec![nombre]);
                }
            }
            2 => abrir_sugerencia(i, true),
            3 => {
                ops::texto_poner(&s.ruta);
                avisar(tr("Ruta copiada"), false);
            }
            _ => {}
        }
    }
}

/// Abre el campo para escribir el nombre de una etiqueta en el panel lateral.
pub(super) fn empezar_etiqueta(i: usize) {
    con(|e| {
        let n = e.nombres_etiquetas.get(i).cloned().unwrap_or_default();
        e.campo = Campo::con(&n);
        e.foco = Foco::Etiqueta(i);
        e.cursor_vis = true;
    });
    pintar();
}

/// Crea una etiqueta y deja escribir su nombre.
pub(super) fn nueva_etiqueta() {
    let n = con(|e| e.colores_etiquetas.iter().filter(|c| **c != 0).count()).unwrap_or(0);
    let i = biblioteca::nueva_etiqueta("", biblioteca::PALETA[(n * 5 + 1) % biblioteca::PALETA.len()].1);
    refrescar_biblioteca();
    empezar_etiqueta(i);
}

/// Termina el cambio de nombre de una etiqueta (lo guarda si se acepta).
fn terminar_etiqueta(aceptar: bool) {
    let Some((i, t)) = con(|e| {
        let Foco::Etiqueta(i) = e.foco else { return None };
        e.foco = Foco::Lista;
        Some((i, e.campo.texto.trim().to_string()))
    })
    .flatten() else {
        return;
    };
    if aceptar && !t.is_empty() {
        biblioteca::renombrar_etiqueta(i, &t);
        refrescar_biblioteca();
    }
    pintar();
}

//! Velocidad de red (todas las tarjetas fisicas) y Wi-Fi (Native Wifi API de Windows).

use windows::core::{GUID, PCWSTR};
use windows::Win32::Foundation::{BOOL, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WiFi::*;

#[derive(Clone, Default)]
pub struct Wlan {
    pub ssid: String,
    pub perfil: String,
    pub senal: u32,
    pub segura: bool,
    pub conectada: bool,
    pub con_perfil: bool,
}

#[derive(Default)]
pub struct Red {
    pub hist_bajada: std::collections::VecDeque<f64>,
    pub hist_subida: std::collections::VecDeque<f64>,
    /// "wifi", "cable" o "" si no hay conexion.
    pub tipo: &'static str,
    pub adaptador: String,
    prev: Option<(u64, u64)>,
    pub bajada: f64,
    pub subida: f64,
    wlan: Option<HANDLE>,
    iface: Option<GUID>,
    pub wifi: Option<Wlan>,
    pub hay_wifi: bool,
    pub redes: Vec<Wlan>,
}

fn texto_wide(w: &[u16]) -> String {
    let fin = w.iter().position(|&c| c == 0).unwrap_or(w.len());
    String::from_utf16_lossy(&w[..fin])
}

fn ssid(s: &DOT11_SSID) -> String {
    String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).to_string()
}

impl Red {
    pub fn new() -> Self {
        let mut r = Red::default();
        unsafe {
            let mut ver = 0u32;
            let mut h = HANDLE::default();
            if WlanOpenHandle(2, None, &mut ver, &mut h) == 0 {
                r.wlan = Some(h);
                let mut lista: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
                if WlanEnumInterfaces(h, None, &mut lista) == 0 && !lista.is_null() {
                    if (*lista).dwNumberOfItems > 0 {
                        r.iface = Some((*lista).InterfaceInfo[0].InterfaceGuid);
                        r.hay_wifi = true;
                    }
                    WlanFreeMemory(lista as *const _);
                }
            }
        }
        r.actualizar();
        r
    }

    pub fn actualizar(&mut self) {
        unsafe {
            let mut t: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut t).is_ok() && !t.is_null() {
                let n = (*t).NumEntries as usize;
                let filas = std::slice::from_raw_parts((*t).Table.as_ptr(), n);
                let (mut ent, mut sal) = (0u64, 0u64);
                let (mut cable, mut wifi) = (None, false);
                for f in filas {
                    let fisica = f.InterfaceAndOperStatusFlags._bitfield & 1 != 0;
                    if fisica && f.OperStatus == IfOperStatusUp && f.Type != 24 {
                        ent += f.InOctets;
                        sal += f.OutOctets;
                        if f.Type == 71 {
                            wifi = true;
                        } else if f.Type == 6 && cable.is_none() {
                            cable = Some(texto_wide(&f.Description));
                        }
                    }
                }
                self.tipo = if wifi { "wifi" } else if cable.is_some() { "cable" } else { "" };
                self.adaptador = cable.unwrap_or_default();
                FreeMibTable(t as *const _);
                if let Some((pe, ps)) = self.prev {
                    self.bajada = ent.saturating_sub(pe) as f64;
                    self.subida = sal.saturating_sub(ps) as f64;
                    for (h, v) in [(&mut self.hist_bajada, self.bajada), (&mut self.hist_subida, self.subida)] {
                        h.push_back(v);
                        while h.len() > 60 {
                            h.pop_front();
                        }
                    }
                }
                self.prev = Some((ent, sal));
            }
        }
        self.wifi = self.conexion();
    }

    fn conexion(&self) -> Option<Wlan> {
        let (h, g) = (self.wlan?, self.iface?);
        unsafe {
            let mut tam = 0u32;
            let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
            if WlanQueryInterface(h, &g, wlan_intf_opcode_current_connection, None, &mut tam, &mut p, None) != 0 || p.is_null() {
                return None;
            }
            let a = &*(p as *const WLAN_CONNECTION_ATTRIBUTES);
            let r = if a.isState == wlan_interface_state_connected {
                Some(Wlan {
                    ssid: ssid(&a.wlanAssociationAttributes.dot11Ssid),
                    perfil: texto_wide(&a.strProfileName),
                    senal: a.wlanAssociationAttributes.wlanSignalQuality,
                    segura: a.wlanSecurityAttributes.bSecurityEnabled.as_bool(),
                    conectada: true,
                    con_perfil: true,
                })
            } else {
                None
            };
            WlanFreeMemory(p);
            r
        }
    }

    /// Pide a Windows que busque redes (el resultado llega en unos segundos).
    pub fn buscar(&self) {
        if let (Some(h), Some(g)) = (self.wlan, self.iface) {
            unsafe {
                let _ = WlanScan(h, &g, None, None, None);
            }
        }
    }

    pub fn listar(&mut self) {
        let (Some(h), Some(g)) = (self.wlan, self.iface) else { return };
        let mut v: Vec<Wlan> = Vec::new();
        unsafe {
            let mut l: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
            if WlanGetAvailableNetworkList(h, &g, 0, None, &mut l) == 0 && !l.is_null() {
                let n = (*l).dwNumberOfItems as usize;
                let redes = std::slice::from_raw_parts((*l).Network.as_ptr(), n);
                for r in redes {
                    let nombre = ssid(&r.dot11Ssid);
                    if nombre.is_empty() {
                        continue;
                    }
                    let w = Wlan {
                        ssid: nombre,
                        perfil: texto_wide(&r.strProfileName),
                        senal: r.wlanSignalQuality,
                        segura: r.bSecurityEnabled.as_bool(),
                        conectada: r.dwFlags & 1 != 0,
                        con_perfil: r.dwFlags & 2 != 0,
                    };
                    match v.iter_mut().find(|x| x.ssid == w.ssid) {
                        Some(x) => {
                            if w.conectada || (w.con_perfil && !x.con_perfil) || w.senal > x.senal {
                                *x = Wlan { conectada: x.conectada || w.conectada, ..w };
                            }
                        }
                        None => v.push(w),
                    }
                }
                WlanFreeMemory(l as *const _);
            }
        }
        v.sort_by(|a, b| b.conectada.cmp(&a.conectada).then(b.senal.cmp(&a.senal)));
        v.truncate(8);
        self.redes = v;
    }

    /// Conecta a una red guardada. Devuelve false si no hay perfil (hay que usar la ventana de Windows).
    pub fn conectar(&self, w: &Wlan) -> bool {
        let (Some(h), Some(g)) = (self.wlan, self.iface) else { return false };
        if !w.con_perfil || w.perfil.is_empty() {
            return false;
        }
        let perfil: Vec<u16> = w.perfil.encode_utf16().chain(Some(0)).collect();
        let p = WLAN_CONNECTION_PARAMETERS {
            wlanConnectionMode: wlan_connection_mode_profile,
            strProfile: PCWSTR(perfil.as_ptr()),
            pDot11Ssid: std::ptr::null_mut(),
            pDesiredBssidList: std::ptr::null_mut(),
            dot11BssType: dot11_BSS_type_any,
            dwFlags: 0,
        };
        unsafe { WlanConnect(self.wlan.unwrap_or(h), &g, &p, None) == 0 }
    }

    pub fn desconectar(&self) {
        if let (Some(h), Some(g)) = (self.wlan, self.iface) {
            unsafe {
                let _ = WlanDisconnect(h, &g, None);
            }
        }
    }
}

/// Velocidad sin decimales y siempre bajo 1000: "850 KB/s", "12 MB/s", "1 GB/s".
pub fn velocidad(bytes: f64) -> String {
    let kb = bytes / 1000.0;
    let (v, u) = if kb < 999.5 {
        (kb, "KB/s")
    } else if kb / 1000.0 < 999.5 {
        (kb / 1000.0, "MB/s")
    } else {
        (kb / 1_000_000.0, "GB/s")
    };
    // Siempre 3 cifras: se rellena con espacios del ancho de un digito para que nada se mueva.
    let n = format!("{}", v.round() as u64);
    format!("{}{n} {u}", "\u{2007}".repeat(3usize.saturating_sub(n.len())))
}

#[allow(dead_code)]
fn _no_usado(_: BOOL) {}

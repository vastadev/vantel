//! Los avisos de Windows y lo que pasa con la ventana cerrada: una tarea del Programador de tareas
//! despierta a Mail a la hora del proximo envio (o cada tantos minutos, si se pidio revisar en segundo
//! plano), hace lo suyo y termina. No hay ningun servicio ni proceso residente.

use windows::core::{Interface, BSTR, HSTRING, VARIANT};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::TaskScheduler::{ITaskService, TaskScheduler, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN};
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

use super::almacen::Almacen;
use super::modelo::*;
use super::rico::escapar;
use crate::i18n::{fmt, tr};

#[derive(Clone, Debug, PartialEq)]
pub struct Novedad {
    pub titulo: String,
    pub texto: String,
    pub mensaje: i64,
    pub silenciosa: bool,
}

pub const PROTOCOLO: &str = "vantel-mail";
const TAREA_ENVIO: &str = "Vantel Mail - Envios";
const TAREA_REVISAR: &str = "Vantel Mail - Revisar";

/// ¿La hora cae en el silencio? (de 22 a 8 pasa por la medianoche).
fn en_silencio(a: &Avisos, hora: u32) -> bool {
    a.silencio && if a.desde <= a.hasta { hora >= a.desde && hora < a.hasta } else { hora >= a.desde || hora < a.hasta }
}

/// El XML de los avisos. Sin vista previa, nada de lo que dice el correo aparece en el.
fn preparar(a: &Avisos, v: &[Novedad]) -> Vec<String> {
    let uno = |t: &str, x: &str, id: i64| {
        let corto = |t: &str| t.chars().take(180).collect::<String>();
        format!("<toast activationType=\"protocol\" launch=\"{PROTOCOLO}:{id}\"><visual><binding template=\"ToastGeneric\"><text>{}</text><text>{}</text></binding></visual></toast>", escapar(&corto(t)), escapar(&corto(x)))
    };
    if !a.previa {
        return vec![uno("Vantel Mail", &if v.len() == 1 { tr("Tienes un correo nuevo").to_string() } else { fmt("Tienes {} novedades", &[&v.len()]) }, 0)];
    }
    if v.len() > 3 {
        let mut q: Vec<&str> = v.iter().map(|n| n.titulo.as_str()).collect();
        q.dedup();
        return vec![uno(&fmt("{} correos nuevos", &[&v.len()]), &q.join(", "), 0)];
    }
    v.iter().map(|n| uno(&n.titulo, &n.texto, n.mensaje)).collect()
}

pub fn mostrar(a: &Avisos, v: &[Novedad]) {
    if !a.activos || v.is_empty() || en_silencio(a, local(ahora()).3) {
        return;
    }
    let r = || -> windows::core::Result<()> {
        let id = crate::asociaciones::APPS.iter().find(|x| x.0 == "--mail").map_or("", |x| x.3);
        let n = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(id))?;
        for x in preparar(a, v) {
            let d = XmlDocument::new()?;
            d.LoadXml(&HSTRING::from(x))?;
            n.Show(&ToastNotification::CreateToastNotification(&d)?)?;
        }
        Ok(())
    };
    if let Err(e) = r() {
        // Sin el contenido: en el registro no va nada de los correos.
        crate::config::log(&format!("Mail, aviso: {e}"));
    }
}

/// Le dice a Windows quien manda los avisos y que hacer al tocarlos.
pub fn registrar() {
    let Some(app) = crate::asociaciones::APPS.iter().find(|x| x.0 == "--mail") else { return };
    let exe = crate::asociaciones::exe_para("--mail").display().to_string();
    // Un PNG con el icono, donde Windows lo pueda leer.
    let icono = crate::config::carpeta().join("mail").join("icono.png");
    if !icono.exists() {
        let _ = std::fs::write(&icono, include_bytes!("../../assets/logo/apps/png/vantel-mail-96.png"));
    }
    let base = format!("Software\\Classes\\AppUserModelId\\{}", app.3);
    let p = format!("Software\\Classes\\{PROTOCOLO}");
    for (k, n, v) in [(base.clone(), "DisplayName", "Vantel Mail".to_string()), (base, "IconUri", icono.display().to_string()), (p.clone(), "", "URL:Vantel Mail".into()), (p.clone(), "URL Protocol", String::new()), (format!("{p}\\shell\\open\\command"), "", format!("\"{exe}\" --mail \"%1\""))] {
        crate::asociaciones::poner(&k, n, &v);
    }
    unsafe {
        let _ = windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(app.3));
    }
}

// --------------------------------------------------------------------------------------- tareas

fn iso(t: i64) -> String {
    let f = local(t);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:00", f.0, f.1, f.2, f.3, f.4)
}

/// `cada`: minutos entre repeticiones. Sin el, corre una sola vez.
fn xml(exe: &str, cuando: i64, cada: Option<u32>) -> String {
    let rep = cada.map(|m| format!("<Repetition><Interval>PT{m}M</Interval><StopAtDurationEnd>false</StopAtDurationEnd></Repetition>")).unwrap_or_default();
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?><Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task"><RegistrationInfo><Description>Vantel Mail</Description></RegistrationInfo>
<Triggers><TimeTrigger>{rep}<StartBoundary>{}</StartBoundary><Enabled>true</Enabled></TimeTrigger></Triggers>
<Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><StartWhenAvailable>true</StartWhenAvailable><RunOnlyIfNetworkAvailable>true</RunOnlyIfNetworkAvailable><ExecutionTimeLimit>PT10M</ExecutionTimeLimit><Priority>7</Priority><Hidden>false</Hidden></Settings>
<Actions Context="Author"><Exec><Command>{}</Command><Arguments>--mail-fondo</Arguments></Exec></Actions></Task>"#,
        iso(cuando),
        escapar(exe)
    )
}

fn servicio() -> windows::core::Result<ITaskService> {
    unsafe {
        let s: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let v = VARIANT::default();
        s.Connect(&v, &v, &v, &v)?;
        s.cast()
    }
}

fn poner(nombre: &str, x: Option<String>) -> windows::core::Result<()> {
    unsafe {
        let raiz = servicio()?.GetFolder(&BSTR::from("\\"))?;
        let v = VARIANT::default();
        match x {
            Some(x) => raiz.RegisterTask(&BSTR::from(nombre), &BSTR::from(x), TASK_CREATE_OR_UPDATE.0, &v, &v, TASK_LOGON_INTERACTIVE_TOKEN, &v).map(|_| ()),
            None => {
                // Que no exista es justo lo que se quiere.
                let _ = raiz.DeleteTask(&BSTR::from(nombre), 0);
                Ok(())
            }
        }
    }
}

/// Deja las tareas como hacen falta ahora: ninguna, si no hay nada esperando.
pub fn programar_tareas(al: &Almacen) {
    static ANTES: std::sync::Mutex<Option<(Option<i64>, u32)>> = std::sync::Mutex::new(None);
    let a = al.ajustes();
    let hay = !al.cuentas().is_empty();
    let fondo = if hay { a.fondo } else { 0 };
    // Al minuto: el Programador no distingue segundos. Si ya paso, en un minuto mas.
    let proximo = [al.proximo_envio(), al.proximo_despertar()].into_iter().flatten().min().filter(|_| hay).map(|t| (t.max(ahora() + 30) + 59) / 60 * 60);
    let mut antes = ANTES.lock().unwrap_or_else(|e| e.into_inner());
    if *antes == Some((proximo, fondo)) {
        return;
    }
    let exe = crate::asociaciones::exe_para("--mail").display().to_string();
    let r = poner(TAREA_ENVIO, proximo.map(|t| xml(&exe, t, None))).and_then(|_| poner(TAREA_REVISAR, (fondo > 0).then(|| xml(&exe, ahora() + fondo as i64 * 60, Some(fondo.clamp(5, 720))))));
    match r {
        Ok(_) => *antes = Some((proximo, fondo)),
        Err(e) => crate::config::log(&format!("Mail, tareas de Windows: {e}")),
    }
}

/// Al desinstalar Vantel no queda nada que intente abrirlo.
pub fn quitar_tareas() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
    }
    let _ = poner(TAREA_ENVIO, None);
    let _ = poner(TAREA_REVISAR, None);
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn silencio_y_vista_previa() {
        let mut a = Avisos { silencio: true, desde: 22, hasta: 8, ..Default::default() };
        assert_eq!([21, 22, 3, 8].map(|h| en_silencio(&a, h)), [false, true, true, false]);
        (a.desde, a.hasta) = (13, 15);
        assert_eq!([12, 13, 15].map(|h| en_silencio(&a, h)), [false, true, false]);
        let n = |t: &str| Novedad { titulo: t.into(), texto: "Clave <b> & \"x\"".into(), mensaje: 5, silenciosa: false };
        let v = preparar(&a, &[n("Ana")]);
        assert!(v[0].contains("vantel-mail:5") && v[0].contains("Clave &lt;b&gt; &amp;"), "{v:?}");
        a.previa = false;
        let v = preparar(&a, &[n("Ana"), n("Beto")]);
        assert!(v.len() == 1 && !v[0].contains("Ana") && !v[0].contains("Clave"));
        a.previa = true;
        assert_eq!(preparar(&a, &vec![n("Ana"); 9]).len(), 1);
    }

    /// Toca el Programador de tareas de este equipo: solo a mano. Crea una, la revisa y la quita.
    #[test]
    #[ignore]
    fn tarea_de_verdad() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let n = "Vantel Mail - Prueba";
        let hay = || std::process::Command::new("schtasks").args(["/Query", "/TN", n, "/XML"]).output().unwrap();
        poner(n, Some(xml("C:\\no existe\\x.exe", ahora() + 5 * DIA, Some(15)))).unwrap();
        let o = hay();
        poner(n, None).unwrap();
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("--mail-fondo"));
        assert!(!hay().status.success(), "no queda nada");
    }

    #[test]
    fn la_tarea_esta_bien_escrita() {
        for x in [xml("C:\\A & B\\VantelMail.exe", 1_800_000_000, None), xml("C:\\x.exe", 1_800_000_000, Some(15))] {
            let d = roxmltree::Document::parse(&x).unwrap();
            let t = |k: &str| d.descendants().find(|n| n.has_tag_name(("http://schemas.microsoft.com/windows/2004/02/mit/task", k))).and_then(|n| n.text()).map(str::to_string);
            assert_eq!((t("Arguments").as_deref(), t("RunOnlyIfNetworkAvailable").as_deref(), t("StartWhenAvailable").as_deref()), (Some("--mail-fondo"), Some("true"), Some("true")));
            assert_eq!(t("Interval").is_some(), x.contains("PT15M"));
        }
    }
}

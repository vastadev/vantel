//! Apps que vienen con Windows y se pueden quitar. Se quitan solo para esta persona y vuelven desde
//! Microsoft Store. Lo que otras apps necesitan va en rojo.

use super::Nivel;

/// (nombre del paquete; con `*` al final, los que empiezan asi, nivel, que es, aviso).
#[rustfmt::skip]
const LISTA: &[(&str, Nivel, &str, &str)] = &[
    ("Microsoft.BingNews", Nivel::Verde, "Noticias de MSN.", ""),
    ("Microsoft.GetHelp", Nivel::Verde, "Ayuda de Microsoft.", ""),
    ("Microsoft.Getstarted", Nivel::Verde, "Consejos para empezar con Windows.", ""),
    ("Microsoft.MicrosoftOfficeHub", Nivel::Verde, "Anuncio de Microsoft 365. No es Office.", ""),
    ("Microsoft.MicrosoftSolitaireCollection", Nivel::Verde, "Solitario, con publicidad.", ""),
    ("Microsoft.WindowsFeedbackHub", Nivel::Verde, "Enviar opiniones a Microsoft.", ""),
    ("Microsoft.WindowsMaps", Nivel::Verde, "Mapas de Windows. Microsoft ya no la mantiene.", ""),
    ("Microsoft.People", Nivel::Verde, "Contactos. Microsoft ya no la mantiene.", ""),
    ("Microsoft.ZuneVideo", Nivel::Verde, "Películas y TV.", ""),
    ("Microsoft.MixedReality.Portal", Nivel::Verde, "Para visores de realidad mixta.", ""),
    ("Microsoft.Microsoft3DViewer", Nivel::Verde, "Visor de modelos 3D.", ""),
    ("Microsoft.3DBuilder", Nivel::Verde, "Crear modelos 3D.", ""),
    ("Microsoft.Print3D", Nivel::Verde, "Impresión 3D.", ""),
    ("Microsoft.SkypeApp", Nivel::Verde, "Skype. Microsoft lo cerró en 2025.", ""),
    ("Microsoft.Wallet", Nivel::Verde, "Microsoft Pay. Ya no funciona.", ""),
    ("Microsoft.OneConnect", Nivel::Verde, "Planes móviles.", ""),
    ("Microsoft.549981C3F5F10", Nivel::Verde, "Cortana. Microsoft la retiró.", ""),
    ("Microsoft.PowerAutomateDesktop", Nivel::Verde, "Automatizar tareas de oficina.", ""),
    ("Microsoft.Windows.DevHome", Nivel::Verde, "Panel para programadores. Microsoft la retiró.", ""),
    ("MicrosoftCorporationII.MicrosoftFamily", Nivel::Verde, "Control parental de Microsoft.", ""),
    ("king.com.*", Nivel::Verde, "Juegos de Candy Crush.", ""),
    ("*.CandyCrush*", Nivel::Verde, "Juegos de Candy Crush.", ""),
    ("Facebook.*", Nivel::Verde, "Facebook, Instagram o Messenger.", ""),
    ("*.TikTok*", Nivel::Verde, "TikTok.", ""),
    ("*.Disney*", Nivel::Verde, "Disney+.", ""),
    ("*.LinkedInforWindows", Nivel::Verde, "LinkedIn.", ""),
    ("Microsoft.Copilot", Nivel::Naranja, "El asistente de Microsoft.", "Se pierden los accesos a Copilot. En internet sigue funcionando."),
    ("Microsoft.BingWeather", Nivel::Naranja, "El tiempo de MSN.", "Vantel ya muestra el clima en la barra."),
    ("Microsoft.BingSearch", Nivel::Naranja, "Resultados de Bing en la búsqueda.", "La búsqueda de Windows deja de mostrar internet."),
    ("Microsoft.OutlookForWindows", Nivel::Naranja, "El Outlook nuevo.", "Si lees tu correo ahí, instala antes otro programa. Tus correos siguen en el servidor."),
    ("microsoft.windowscommunicationsapps", Nivel::Naranja, "Correo y Calendario de antes.", "Si lees tu correo ahí, instala antes otro programa."),
    ("MSTeams", Nivel::Naranja, "Microsoft Teams.", "No lo quites si lo usas para trabajar o estudiar."),
    ("MicrosoftTeams", Nivel::Naranja, "Microsoft Teams personal.", "No lo quites si lo usas para trabajar o estudiar."),
    ("Microsoft.YourPhone", Nivel::Naranja, "Enlace Móvil: tu teléfono en el PC.", "Dejas de ver los mensajes y llamadas del teléfono."),
    ("Microsoft.Todos", Nivel::Naranja, "Microsoft To Do.", "Tus listas siguen en tu cuenta de Microsoft."),
    ("Clipchamp.Clipchamp", Nivel::Naranja, "Editor de video.", "Los proyectos guardados solo en este PC se pierden."),
    ("SpotifyAB.SpotifyMusic", Nivel::Naranja, "Spotify.", "Tendrás que bajar otra vez la música que tengas sin conexión."),
    ("Microsoft.ZuneMusic", Nivel::Naranja, "Reproductor multimedia.", "Quita también el reproductor de Windows 11. Ten otro instalado, como Vantel Música."),
    ("Microsoft.WindowsSoundRecorder", Nivel::Naranja, "Grabadora de sonidos.", "Las grabaciones guardadas en la app se borran: cópialas antes."),
    ("Microsoft.MicrosoftStickyNotes", Nivel::Naranja, "Notas adhesivas.", "Si no iniciaste sesión en la app, tus notas se borran: cópialas antes."),
    ("Microsoft.WindowsAlarms", Nivel::Naranja, "Reloj y alarmas.", "Se pierden las alarmas que tengas ahí."),
    ("Microsoft.WindowsCamera", Nivel::Naranja, "Cámara.", "Las demás apps siguen usando la cámara, pero no tendrás con qué sacar una foto."),
    ("MicrosoftCorporationII.QuickAssist", Nivel::Naranja, "Asistencia rápida: control a distancia.", "Nadie podrá ayudarte por esa vía. También la usan muchas estafas."),
    ("Microsoft.GamingApp", Nivel::Naranja, "La app de Xbox.", "La necesitas para Game Pass y para algunos juegos de la tienda."),
    ("Microsoft.XboxGamingOverlay", Nivel::Naranja, "La barra de juegos (Windows + G).", "Algunos juegos muestran un aviso al abrir hasta que la reinstales."),
    ("MicrosoftWindows.Client.WebExperience", Nivel::Naranja, "Widgets y noticias.", "El panel de widgets deja de abrirse."),
    ("Microsoft.XboxIdentityProvider", Nivel::Rojo, "Inicio de sesión de Xbox.", "Minecraft y otros juegos no podrán iniciar sesión."),
    ("Microsoft.WindowsStore", Nivel::Rojo, "Microsoft Store.", "Sin ella no puedes instalar ni actualizar las demás apps, y cuesta recuperarla."),
    ("Microsoft.DesktopAppInstaller", Nivel::Rojo, "Instalador de aplicaciones (winget).", "Vantel lo usa para actualizar tus programas."),
    ("Microsoft.Windows.Photos", Nivel::Rojo, "Fotos.", "Windows se queda sin visor de fotos si no tienes otro."),
    ("Microsoft.WindowsCalculator", Nivel::Rojo, "Calculadora.", "No ocupa casi nada y se usa más de lo que uno cree."),
    ("Microsoft.WindowsNotepad", Nivel::Rojo, "Bloc de notas.", "Muchos programas lo abren para mostrar textos."),
    ("Microsoft.WindowsTerminal", Nivel::Rojo, "Terminal.", "Es donde se abren PowerShell y el Símbolo del sistema."),
];

#[derive(Clone, Debug)]
pub struct AppWin {
    pub paquete: String,
    pub nombre: String,
    pub que: &'static str,
    pub aviso: &'static str,
    pub nivel: Nivel,
}

pub fn conocida(nombre: &str) -> Option<(Nivel, &'static str, &'static str)> {
    LISTA.iter().find(|x| super::limpieza::calza(x.0, nombre)).map(|x| (x.1, x.2, x.3))
}

/// Las que estan instaladas para esta persona. Tarda un poco: va en un hilo.
pub fn listar() -> Vec<AppWin> {
    use windows::core::HSTRING;
    use windows::Management::Deployment::PackageManager;
    let _ = unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED) };
    let mut v = Vec::new();
    let Ok(l) = PackageManager::new().and_then(|p| p.FindPackagesByUserSecurityId(&HSTRING::new())) else { return v };
    for p in l {
        let Ok(id) = p.Id() else { continue };
        let (Ok(n), Ok(full)) = (id.Name(), id.FullName()) else { continue };
        let n = n.to_string();
        if p.IsFramework().unwrap_or(true) || p.IsResourcePackage().unwrap_or(false) {
            continue;
        }
        let Some((nivel, que, aviso)) = conocida(&n) else { continue };
        let visible = p.DisplayName().map(|d| d.to_string()).ok().filter(|d| !d.is_empty() && !d.starts_with("ms-resource")).unwrap_or(n);
        v.push(AppWin { paquete: full.to_string(), nombre: visible, que, aviso, nivel });
    }
    v.sort_by_key(|a| (a.nivel as u8, a.nombre.to_lowercase()));
    v.dedup_by(|a, b| a.paquete == b.paquete);
    v
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn cada_una_con_su_aviso() {
        for (n, nivel, que, aviso) in LISTA {
            assert!(!que.is_empty() && (*nivel == Nivel::Verde) == aviso.is_empty(), "{n}");
            assert_eq!(LISTA.iter().filter(|x| x.0 == *n).count(), 1, "{n}");
        }
        assert_eq!(conocida("king.com.CandyCrushSaga").unwrap().0, Nivel::Verde);
        assert_eq!(conocida("Microsoft.WindowsStore").unwrap().0, Nivel::Rojo);
        assert!(conocida("Microsoft.VCLibs.140.00").is_none() && conocida("Contoso.App").is_none());
    }
}

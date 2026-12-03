; Vantel - instalador (Inno Setup 6)
; Hecho por Instinct (02/12/2026). Convencion de nombre: vantel-setup-<version>.exe
; (el servidor lo reconoce solo en /home/vantel/releases/<canal>).
; Solo 64 bits, una sola version. Espanol predeterminado, estructura lista para mas idiomas.
; Instala por usuario en %LOCALAPPDATA%\Programs\Vantel: no pide admin (sin UAC).

#define AppVersion "0.3.4"

[Setup]
AppId={{7F3A2C1E-9B4D-4E8F-A6C5-2D1B0E9F8A77}}
AppName=Vantel
AppVersion={#AppVersion}
AppVerName=Vantel {#AppVersion}
AppPublisher=capataz.cl
AppPublisherURL=https://vantel.capataz.cl
AppSupportURL=https://vantel.capataz.cl
AppUpdatesURL=https://vantel.capataz.cl
AppCopyright=(c) 2026 capataz.cl
DefaultDirName={localappdata}\Programs\Vantel
DefaultGroupName=Vantel
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\salida
OutputBaseFilename=vantel-setup-{#AppVersion}
SetupIconFile=..\app\assets\logo\vantel.ico
UninstallDisplayIcon={app}\vantel.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
; Idioma: espanol predeterminado (primero en la lista); el instalador usa el idioma
; de Windows si esta en la lista y si no, el primero. Para sumar idiomas: otra linea
; en [Languages] y su bloque [CustomMessages].
ShowLanguageDialog=no
DisableProgramGroupPage=yes

[Languages]
; Por ahora solo espanol (decision del autor 02/12): la app aun no tiene ingles;
; el ingles del instalador llegara junto con la traduccion de la app.
; Para agregar un idioma: otra linea Name: aqui y su bloque en [CustomMessages].
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"

[Tasks]
Name: "autoinicio"; Description: "{cm:TareaAuto}"; GroupDescription: "{cm:GrupoAuto}"; Flags: checkedonce
; Revision 02/12/2026: el acceso del escritorio es una opcion aparte (antes dependia del autoinicio).
Name: "escritorio"; Description: "{cm:TareaEscritorio}"; GroupDescription: "{cm:GrupoAccesos}"; Flags: checkedonce
Name: "autoact"; Description: "{cm:TareaAutoAct}"; GroupDescription: "{cm:GrupoAuto}"; Flags: checkedonce

[Files]
Source: "..\app\target\release\vantel.exe"; DestDir: "{app}"; Flags: ignoreversion
; Si la casilla de actualizaciones automaticas viene desmarcada, la app parte con ellas apagadas.
Source: "flags\sin-autoact.txt"; DestDir: "{app}"; DestName: "sin-actualizaciones-auto"; Flags: ignoreversion; Check: not WizardIsTaskSelected('autoact')

[Icons]
Name: "{group}\Vantel"; Filename: "{app}\vantel.exe"; IconFilename: "{app}\vantel.exe"
Name: "{group}\Configurar Vantel"; Filename: "{app}\vantel.exe"; Parameters: "--configurar"
Name: "{group}\Desinstalar Vantel"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Vantel"; Filename: "{app}\vantel.exe"; Tasks: escritorio

[Registry]
; Autoinicio con Windows (opcion recomendada, marcada de fabrica; se apaga en Configurar).
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Vantel"; ValueData: """{app}\vantel.exe"""; Tasks: autoinicio; Flags: uninsdeletevalue

[Run]
Filename: "{app}\vantel.exe"; Description: "{cm:AbrirAhora}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Antes de quitar los archivos: cierra Vantel (guardian, barra y Configurar) para que el exe
; no quede en uso, y despues apaga el autoinicio y devuelve la barra de Windows
; (tambien sirve de rescate: vantel.exe --restaurar).
; Revision 02/12/2026: antes llevaba "skipifnotsilent", que saltaba este paso
; justo en la desinstalacion normal (no silenciosa) desde Configuracion de Windows.
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM vantel.exe"; RunOnceId: "cerrar_vantel"; Flags: runhidden waituntilterminated
Filename: "{app}\vantel.exe"; Parameters: "--restaurar"; RunOnceId: "restaurar_barra"; Flags: waituntilterminated

[InstallDelete]
; Reinstalar con la casilla marcada quita la marca de "actualizaciones automaticas apagadas".
Type: files; Name: "{app}\sin-actualizaciones-auto"; Check: WizardIsTaskSelected('autoact')

[UninstallDelete]
; La config del usuario (%APPDATA%\Vantel) NO se borra: al reinstalar recupera todo.
Type: filesandordirs; Name: "{app}"

[CustomMessages]
spanish.TareaAuto=Abrir Vantel al iniciar Windows (recomendado)
spanish.GrupoAuto=Inicio con Windows:
spanish.AbrirAhora=Abrir Vantel ahora
spanish.TareaEscritorio=Crear un acceso directo en el escritorio
spanish.TareaAutoAct=Activar actualizaciones automaticas (recomendado)
spanish.GrupoAccesos=Accesos directos:

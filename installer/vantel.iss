; Vantel - instalador (Inno Setup 6)
; Nombre de salida: Vantel-Setup.exe, el mismo que usa el boton Descargar de la web.
; Solo 64 bits, una sola version. 1.0.0: 8 idiomas (en predeterminado), se elige al instalar.
; Instala por usuario en %LOCALAPPDATA%\Programs\Vantel: no pide admin (sin UAC).

#ifndef AppVersion
#define AppVersion "1.0.12"
#endif
#ifndef ExeOrigen
#define ExeOrigen "..\target\release\vantel.exe"
#endif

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
OutputBaseFilename=Vantel-Setup
SetupIconFile=..\assets\logo\vantel.ico
UninstallDisplayIcon={app}\vantel.exe
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
; 1.0.0: el instalador pregunta el idioma (en, es, pt-BR, zh-CN, ru, de, fr, ja) y lo deja
; guardado para la app (archivo idioma-instalador, ver [Code]). Se cambia despues en Configurar.
ShowLanguageDialog=yes
UsePreviousLanguage=no
DisableProgramGroupPage=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "chinesesimplified"; MessagesFile: "idiomas\ChineseSimplified.isl"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"

[Tasks]
Name: "autoinicio"; Description: "{cm:TareaAuto}"; GroupDescription: "{cm:GrupoAuto}"; Flags: checkedonce
; el acceso del escritorio es una opcion aparte (antes dependia del autoinicio).
Name: "escritorio"; Description: "{cm:TareaEscritorio}"; GroupDescription: "{cm:GrupoAccesos}"; Flags: checkedonce
Name: "autoact"; Description: "{cm:TareaAutoAct}"; GroupDescription: "{cm:GrupoAuto}"; Flags: checkedonce

[Files]
Source: "{#ExeOrigen}"; DestDir: "{app}"; Flags: ignoreversion
; Motor de Vantel PDF (PDFium, licencia BSD) y sus licencias. El CI lo baja con version y SHA-256 fijos.
Source: "..\vendor\pdfium\pdfium.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\vendor\pdfium\LICENCIAS-PDFIUM.txt"; DestDir: "{app}"; Flags: ignoreversion
; Si la casilla de actualizaciones automaticas viene desmarcada, la app parte con ellas apagadas.
Source: "flags\sin-autoact.txt"; DestDir: "{app}"; DestName: "sin-actualizaciones-auto"; Flags: ignoreversion; Check: not WizardIsTaskSelected('autoact')

[Icons]
Name: "{group}\Vantel"; Filename: "{app}\vantel.exe"; IconFilename: "{app}\vantel.exe"
Name: "{group}\{cm:AccesoConfigurar}"; Filename: "{app}\vantel.exe"; Parameters: "--configurar"
Name: "{group}\{cm:AccesoDesinstalar}"; Filename: "{uninstallexe}"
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
; antes llevaba "skipifnotsilent", que saltaba este paso
; justo en la desinstalacion normal (no silenciosa) desde Configuracion de Windows.
Filename: "{sys}\taskkill.exe"; Parameters: "/F /IM vantel.exe"; RunOnceId: "cerrar_vantel"; Flags: runhidden waituntilterminated
Filename: "{app}\vantel.exe"; Parameters: "--restaurar"; RunOnceId: "restaurar_barra"; Flags: waituntilterminated

[InstallDelete]
; Reinstalar con la casilla marcada quita la marca de "actualizaciones automaticas apagadas".
Type: files; Name: "{app}\sin-actualizaciones-auto"; Check: WizardIsTaskSelected('autoact')
; Accesos con nombre fijo de versiones anteriores (ahora siguen el idioma del instalador).
Type: files; Name: "{group}\Configurar Vantel.lnk"
Type: files; Name: "{group}\Desinstalar Vantel.lnk"

[UninstallDelete]
; La config del usuario (%APPDATA%\Vantel) NO se borra: al reinstalar recupera todo.
Type: filesandordirs; Name: "{app}"

[CustomMessages]
english.TareaAuto=Open Vantel when Windows starts (recommended)
english.GrupoAuto=Start with Windows:
english.AbrirAhora=Open Vantel now
english.AccesoConfigurar=Vantel Settings
english.AccesoDesinstalar=Uninstall Vantel
english.TareaEscritorio=Create a desktop shortcut
english.TareaAutoAct=Turn on automatic updates (recommended)
english.GrupoAccesos=Shortcuts:
spanish.TareaAuto=Abrir Vantel al iniciar Windows (recomendado)
spanish.GrupoAuto=Inicio con Windows:
spanish.AbrirAhora=Abrir Vantel ahora
spanish.AccesoConfigurar=Configurar Vantel
spanish.AccesoDesinstalar=Desinstalar Vantel
spanish.TareaEscritorio=Crear un acceso directo en el escritorio
spanish.TareaAutoAct=Activar actualizaciones automáticas (recomendado)
spanish.GrupoAccesos=Accesos directos:
brazilianportuguese.TareaAuto=Abrir o Vantel ao iniciar o Windows (recomendado)
brazilianportuguese.GrupoAuto=Início com o Windows:
brazilianportuguese.AbrirAhora=Abrir o Vantel agora
brazilianportuguese.AccesoConfigurar=Configurações do Vantel
brazilianportuguese.AccesoDesinstalar=Desinstalar o Vantel
brazilianportuguese.TareaEscritorio=Criar um atalho na área de trabalho
brazilianportuguese.TareaAutoAct=Ativar atualizações automáticas (recomendado)
brazilianportuguese.GrupoAccesos=Atalhos:
chinesesimplified.TareaAuto=Windows 启动时打开 Vantel（推荐）
chinesesimplified.GrupoAuto=随 Windows 启动：
chinesesimplified.AbrirAhora=立即打开 Vantel
chinesesimplified.AccesoConfigurar=Vantel 设置
chinesesimplified.AccesoDesinstalar=卸载 Vantel
chinesesimplified.TareaEscritorio=创建桌面快捷方式
chinesesimplified.TareaAutoAct=启用自动更新（推荐）
chinesesimplified.GrupoAccesos=快捷方式：
russian.TareaAuto=Запускать Vantel при старте Windows (рекомендуется)
russian.GrupoAuto=Автозапуск с Windows:
russian.AbrirAhora=Открыть Vantel сейчас
russian.AccesoConfigurar=Параметры Vantel
russian.AccesoDesinstalar=Удалить Vantel
russian.TareaEscritorio=Создать ярлык на рабочем столе
russian.TareaAutoAct=Включить автоматические обновления (рекомендуется)
russian.GrupoAccesos=Ярлыки:
german.TareaAuto=Vantel beim Start von Windows öffnen (empfohlen)
german.GrupoAuto=Mit Windows starten:
german.AbrirAhora=Vantel jetzt öffnen
german.AccesoConfigurar=Vantel-Einstellungen
german.AccesoDesinstalar=Vantel deinstallieren
german.TareaEscritorio=Verknüpfung auf dem Desktop erstellen
german.TareaAutoAct=Automatische Updates aktivieren (empfohlen)
german.GrupoAccesos=Verknüpfungen:
french.TareaAuto=Ouvrir Vantel au démarrage de Windows (recommandé)
french.GrupoAuto=Démarrage avec Windows :
french.AbrirAhora=Ouvrir Vantel maintenant
french.AccesoConfigurar=Paramètres de Vantel
french.AccesoDesinstalar=Désinstaller Vantel
french.TareaEscritorio=Créer un raccourci sur le Bureau
french.TareaAutoAct=Activer les mises à jour automatiques (recommandé)
french.GrupoAccesos=Raccourcis :
japanese.TareaAuto=Windows の起動時に Vantel を開く（推奨）
japanese.GrupoAuto=Windows と同時に起動：
japanese.AbrirAhora=今すぐ Vantel を開く
japanese.AccesoConfigurar=Vantel の設定
japanese.AccesoDesinstalar=Vantel をアンインストール
japanese.TareaEscritorio=デスクトップにショートカットを作成
japanese.TareaAutoAct=自動更新を有効にする（推奨）
japanese.GrupoAccesos=ショートカット：

[Code]
{ 1.0.0: guarda el idioma elegido en el instalador para que la app lo use en el primer arranque. }
function CodigoIdioma(): String;
begin
  Result := 'en';
  if ActiveLanguage = 'spanish' then Result := 'es'
  else if ActiveLanguage = 'brazilianportuguese' then Result := 'pt'
  else if ActiveLanguage = 'chinesesimplified' then Result := 'zh'
  else if ActiveLanguage = 'russian' then Result := 'ru'
  else if ActiveLanguage = 'german' then Result := 'de'
  else if ActiveLanguage = 'french' then Result := 'fr'
  else if ActiveLanguage = 'japanese' then Result := 'ja';
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if CurStep = ssPostInstall then
    SaveStringToFile(ExpandConstant('{app}\idioma-instalador'), CodigoIdioma(), False);
end;

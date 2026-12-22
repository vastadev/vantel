; Vantel - instalador (Inno Setup 6)
; Nombre de salida: Vantel-Setup.exe, el mismo que usa el boton Descargar de la web.
; Solo 64 bits, una sola version. 1.0.0: 8 idiomas (en predeterminado), se elige al instalar.
; Instala por usuario en %LOCALAPPDATA%\Programs\Vantel: no pide admin (sin UAC).

#ifndef AppVersion
#define AppVersion "2.5.11"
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
; Datos de version del propio instalador (sin esto, Windows muestra 0.0.0.0).
VersionInfoVersion={#AppVersion}
VersionInfoProductVersion={#AppVersion}
VersionInfoProductTextVersion={#AppVersion}
VersionInfoOriginalFileName=Vantel-Setup.exe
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
; Las imagenes salen de generar_imagenes.py (una por escala de pantalla).
WizardImageFile=img\lado-164.bmp,img\lado-246.bmp,img\lado-328.bmp,img\lado-410.bmp
WizardSmallImageFile=img\logo-55.bmp,img\logo-83.bmp,img\logo-110.bmp,img\logo-138.bmp
; Bienvenida con lo que trae; la pagina "Listo para instalar" sobra. El recorrido completo lo abre
; Vantel la primera vez que corre (src/recorrido.rs): asi sale tambien al actualizar, que es silencioso.
DisableWelcomePage=no
DisableReadyPage=yes
CloseApplications=yes
RestartApplications=no
; 1.0.0: el instalador pregunta el idioma (en, es, pt-BR, zh-CN, ru, de, fr, ja) y lo deja
; guardado para la app (archivo idioma-instalador, ver [Code]). Se cambia despues en Configurar.
ShowLanguageDialog=yes
UsePreviousLanguage=no
DisableProgramGroupPage=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"; InfoBeforeFile: "privacidad\en.txt"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"; InfoBeforeFile: "privacidad\es.txt"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"; InfoBeforeFile: "privacidad\pt.txt"
Name: "chinesesimplified"; MessagesFile: "idiomas\ChineseSimplified.isl"; InfoBeforeFile: "privacidad\zh.txt"
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"; InfoBeforeFile: "privacidad\ru.txt"
Name: "german"; MessagesFile: "compiler:Languages\German.isl"; InfoBeforeFile: "privacidad\de.txt"
Name: "french"; MessagesFile: "compiler:Languages\French.isl"; InfoBeforeFile: "privacidad\fr.txt"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"; InfoBeforeFile: "privacidad\ja.txt"

[Tasks]
Name: "autoinicio"; Description: "{cm:TareaAuto}"; GroupDescription: "{cm:GrupoAuto}"; Flags: checkedonce
; el acceso del escritorio es una opcion aparte (antes dependia del autoinicio).
Name: "escritorio"; Description: "{cm:TareaEscritorio}"; GroupDescription: "{cm:GrupoAccesos}"; Flags: checkedonce
Name: "autoact"; Description: "{cm:TareaAutoAct}"; GroupDescription: "{cm:GrupoAuto}"; Flags: checkedonce
; Sin "checkedonce": si no, saldria desmarcada para quien actualiza y perderia su clima.
Name: "ubicacion"; Description: "{cm:TareaUbicacion}"; GroupDescription: "{cm:GrupoPrivacidad}"

[Files]
Source: "{#ExeOrigen}"; DestDir: "{app}"; Flags: ignoreversion
; Motor de Vantel PDF (PDFium, licencia BSD) y sus licencias. El CI lo baja con version y SHA-256 fijos.
Source: "..\vendor\pdfium\pdfium.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\vendor\pdfium\LICENCIAS-PDFIUM.txt"; DestDir: "{app}"; Flags: ignoreversion
; Si la casilla de actualizaciones automaticas viene desmarcada, la app parte con ellas apagadas.
Source: "flags\sin-autoact.txt"; DestDir: "{app}"; DestName: "sin-actualizaciones-auto"; Flags: ignoreversion; Check: not WizardIsTaskSelected('autoact')
; Igual con la ubicacion aproximada del clima. Solo cuando la persona ve la casilla: una actualizacion
; silenciosa no cambia lo que haya elegido despues en Ajustes.
Source: "flags\sin-ubicacion.txt"; DestDir: "{app}"; DestName: "sin-ubicacion"; Flags: ignoreversion; Check: SinUbicacion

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
; Actualizacion pedida desde Vantel: se vuelve a abrir solo.
Filename: "{app}\vantel.exe"; Flags: nowait; Check: EsActualizacion

[UninstallRun]
; Antes de quitar los archivos: Vantel cierra su guardian, su barra y sus apps (--cerrar) para que el
; exe no quede en uso, y despues apaga el autoinicio y devuelve la barra de Windows
; (tambien sirve de rescate: vantel.exe --restaurar).
; antes llevaba "skipifnotsilent", que saltaba este paso
; justo en la desinstalacion normal (no silenciosa) desde Configuracion de Windows.
Filename: "{app}\vantel.exe"; Parameters: "--cerrar"; RunOnceId: "cerrar_vantel"; Flags: waituntilterminated
Filename: "{app}\vantel.exe"; Parameters: "--restaurar"; RunOnceId: "restaurar_barra"; Flags: waituntilterminated

[InstallDelete]
; Reinstalar con la casilla marcada quita la marca de "actualizaciones automaticas apagadas".
Type: files; Name: "{app}\sin-actualizaciones-auto"; Check: WizardIsTaskSelected('autoact')
Type: files; Name: "{app}\sin-ubicacion"
; Accesos con nombre fijo de versiones anteriores (ahora siguen el idioma del instalador).
Type: files; Name: "{group}\Configurar Vantel.lnk"
Type: files; Name: "{group}\Configurações do Vantel.lnk"
Type: files; Name: "{group}\Параметры Vantel.lnk"
Type: files; Name: "{group}\Vantel-Einstellungen.lnk"
Type: files; Name: "{group}\Paramètres de Vantel.lnk"
Type: files; Name: "{group}\Vantel の設定.lnk"
Type: files; Name: "{group}\Desinstalar Vantel.lnk"

[UninstallDelete]
; La config del usuario (%APPDATA%\Vantel) NO se borra: al reinstalar recupera todo.
Type: filesandordirs; Name: "{app}"

[Messages]
; La bienvenida cuenta lo que trae. En cada version grande se cambia junto con el recorrido.
english.WelcomeLabel1=Vantel 2 for Windows
english.WelcomeLabel2=A top bar, a dock and nine apps that work together:%n%n•  Notch with controls, agenda and music%n•  File explorer with tabs and instant search%n•  Screenshots and screen recording%n•  Downloads, video and music%n•  PDF, notes and file conversion%n•  Task manager, updater and uninstaller%n%nWhen it finishes, Vantel opens with a short tour.
spanish.WelcomeLabel1=Vantel 2 para Windows
spanish.WelcomeLabel2=Una barra, un dock y nueve apps que trabajan juntas:%n%n•  Notch con controles, agenda y música%n•  Explorador con pestañas y búsqueda al instante%n•  Captura y grabación de pantalla%n•  Descargas, video y música%n•  PDF, notas y conversión de archivos%n•  Tareas, actualizador y desinstalador%n%nAl terminar, Vantel se abre con un recorrido corto.
brazilianportuguese.WelcomeLabel1=Vantel 2 para Windows
brazilianportuguese.WelcomeLabel2=Uma barra, um dock e nove apps que trabalham juntos:%n%n•  Notch com controles, agenda e música%n•  Explorador com abas e busca instantânea%n•  Captura e gravação de tela%n•  Downloads, vídeo e música%n•  PDF, notas e conversão de arquivos%n•  Tarefas, atualizador e desinstalador%n%nAo terminar, o Vantel abre com um tour rápido.
chinesesimplified.WelcomeLabel1=适用于 Windows 的 Vantel 2
chinesesimplified.WelcomeLabel2=一个顶栏、一个程序坞和九个协同工作的应用：%n%n•  刘海：控制、日程和音乐%n•  带标签页和即时搜索的文件管理器%n•  截图和录屏%n•  下载、视频和音乐%n•  PDF、笔记和文件转换%n•  任务管理、更新和卸载%n%n安装完成后，Vantel 会打开一个简短导览。
russian.WelcomeLabel1=Vantel 2 для Windows
russian.WelcomeLabel2=Панель, док и девять приложений, которые работают вместе:%n%n•  Нотч с управлением, планами и музыкой%n•  Проводник с вкладками и мгновенным поиском%n•  Снимки и запись экрана%n•  Загрузки, видео и музыка%n•  PDF, заметки и преобразование файлов%n•  Задачи, обновление и удаление программ%n%nПосле установки Vantel откроется с коротким обзором.
german.WelcomeLabel1=Vantel 2 für Windows
german.WelcomeLabel2=Eine Leiste, ein Dock und neun Apps, die zusammenarbeiten:%n%n•  Notch mit Steuerung, Agenda und Musik%n•  Explorer mit Tabs und Sofortsuche%n•  Bildschirmfotos und -aufnahmen%n•  Downloads, Video und Musik%n•  PDF, Notizen und Dateiumwandlung%n•  Task-Manager, Updater und Deinstaller%n%nDanach öffnet sich Vantel mit einem kurzen Rundgang.
french.WelcomeLabel1=Vantel 2 pour Windows
french.WelcomeLabel2=Une barre, un dock et neuf applications qui travaillent ensemble :%n%n•  Notch avec contrôles, agenda et musique%n•  Explorateur à onglets et recherche instantanée%n•  Captures et enregistrement d'écran%n•  Téléchargements, vidéo et musique%n•  PDF, notes et conversion de fichiers%n•  Tâches, mises à jour et désinstallation%n%nÀ la fin, Vantel s'ouvre avec une courte visite.
japanese.WelcomeLabel1=Windows 用 Vantel 2
japanese.WelcomeLabel2=バー、ドック、そして連携する 9 つのアプリ：%n%n•  操作、予定、音楽をまとめたノッチ%n•  タブと瞬時検索のエクスプローラー%n•  画面の撮影と録画%n•  ダウンロード、動画、音楽%n•  PDF、メモ、ファイル変換%n•  タスク管理、更新、アンインストール%n%n完了すると、Vantel が短いツアーとともに開きます。

[CustomMessages]
english.TareaUbicacion=Show the weather for my approximate location
english.GrupoPrivacidad=Privacy:
english.TareaAuto=Open Vantel when Windows starts (recommended)
english.GrupoAuto=Start with Windows:
english.AbrirAhora=Open Vantel and take the tour
english.AccesoConfigurar=Vantel Settings
english.AccesoDesinstalar=Uninstall Vantel
english.TareaEscritorio=Create a desktop shortcut
english.TareaAutoAct=Turn on automatic updates (recommended)
english.GrupoAccesos=Shortcuts:
spanish.TareaUbicacion=Mostrar el clima de mi ubicación aproximada
spanish.GrupoPrivacidad=Privacidad:
spanish.TareaAuto=Abrir Vantel al iniciar Windows (recomendado)
spanish.GrupoAuto=Inicio con Windows:
spanish.AbrirAhora=Abrir Vantel y ver el recorrido
spanish.AccesoConfigurar=Vantel Ajustes
spanish.AccesoDesinstalar=Desinstalar Vantel
spanish.TareaEscritorio=Crear un acceso directo en el escritorio
spanish.TareaAutoAct=Activar actualizaciones automáticas (recomendado)
spanish.GrupoAccesos=Accesos directos:
brazilianportuguese.TareaUbicacion=Mostrar o clima da minha localização aproximada
brazilianportuguese.GrupoPrivacidad=Privacidade:
brazilianportuguese.TareaAuto=Abrir o Vantel ao iniciar o Windows (recomendado)
brazilianportuguese.GrupoAuto=Início com o Windows:
brazilianportuguese.AbrirAhora=Abrir o Vantel e ver o tour
brazilianportuguese.AccesoConfigurar=Vantel Configurações
brazilianportuguese.AccesoDesinstalar=Desinstalar o Vantel
brazilianportuguese.TareaEscritorio=Criar um atalho na área de trabalho
brazilianportuguese.TareaAutoAct=Ativar atualizações automáticas (recomendado)
brazilianportuguese.GrupoAccesos=Atalhos:
chinesesimplified.TareaUbicacion=显示我大致所在位置的天气
chinesesimplified.GrupoPrivacidad=隐私：
chinesesimplified.TareaAuto=Windows 启动时打开 Vantel（推荐）
chinesesimplified.GrupoAuto=随 Windows 启动：
chinesesimplified.AbrirAhora=打开 Vantel 并查看导览
chinesesimplified.AccesoConfigurar=Vantel 设置
chinesesimplified.AccesoDesinstalar=卸载 Vantel
chinesesimplified.TareaEscritorio=创建桌面快捷方式
chinesesimplified.TareaAutoAct=启用自动更新（推荐）
chinesesimplified.GrupoAccesos=快捷方式：
russian.TareaUbicacion=Показывать погоду для моего примерного местоположения
russian.GrupoPrivacidad=Конфиденциальность:
russian.TareaAuto=Запускать Vantel при старте Windows (рекомендуется)
russian.GrupoAuto=Автозапуск с Windows:
russian.AbrirAhora=Открыть Vantel и посмотреть обзор
russian.AccesoConfigurar=Vantel Настройки
russian.AccesoDesinstalar=Удалить Vantel
russian.TareaEscritorio=Создать ярлык на рабочем столе
russian.TareaAutoAct=Включить автоматические обновления (рекомендуется)
russian.GrupoAccesos=Ярлыки:
german.TareaUbicacion=Wetter für meinen ungefähren Standort anzeigen
german.GrupoPrivacidad=Datenschutz:
german.TareaAuto=Vantel beim Start von Windows öffnen (empfohlen)
german.GrupoAuto=Mit Windows starten:
german.AbrirAhora=Vantel öffnen und Rundgang ansehen
german.AccesoConfigurar=Vantel Einstellungen
german.AccesoDesinstalar=Vantel deinstallieren
german.TareaEscritorio=Verknüpfung auf dem Desktop erstellen
german.TareaAutoAct=Automatische Updates aktivieren (empfohlen)
german.GrupoAccesos=Verknüpfungen:
french.TareaUbicacion=Afficher la météo de ma position approximative
french.GrupoPrivacidad=Confidentialité :
french.TareaAuto=Ouvrir Vantel au démarrage de Windows (recommandé)
french.GrupoAuto=Démarrage avec Windows :
french.AbrirAhora=Ouvrir Vantel et voir la visite
french.AccesoConfigurar=Vantel Paramètres
french.AccesoDesinstalar=Désinstaller Vantel
french.TareaEscritorio=Créer un raccourci sur le Bureau
french.TareaAutoAct=Activer les mises à jour automatiques (recommandé)
french.GrupoAccesos=Raccourcis :
japanese.TareaUbicacion=おおよその現在地の天気を表示
japanese.GrupoPrivacidad=プライバシー：
japanese.TareaAuto=Windows の起動時に Vantel を開く（推奨）
japanese.GrupoAuto=Windows と同時に起動：
japanese.AbrirAhora=Vantel を開いてツアーを見る
japanese.AccesoConfigurar=Vantel 設定
japanese.AccesoDesinstalar=Vantel をアンインストール
japanese.TareaEscritorio=デスクトップにショートカットを作成
japanese.TareaAutoAct=自動更新を有効にする（推奨）
japanese.GrupoAccesos=ショートカット：

[Code]
var
  Terminado: Boolean;

{ Vantel abrio este instalador para actualizarse (src/actualizacion.rs) y se esta cerrando. }
function EsActualizacion(): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/ACTUALIZAR') = 0 then
      Result := True;
end;

{ Desmarcaron «Mostrar el clima de mi ubicacion aproximada». }
function SinUbicacion(): Boolean;
begin
  Result := not WizardSilent and not WizardIsTaskSelected('ubicacion');
end;

{ Espera hasta un minuto a que Vantel termine de cerrar. Si queda algo abierto, lo cierra Windows
  (CloseApplications). }
function InitializeSetup(): Boolean;
var
  I: Integer;
begin
  Result := True;
  if EsActualizacion() then
    for I := 1 to 240 do
    begin
      if not CheckForMutexes('Local\Vantel_instancia_unica,Local\Vantel_guardian') then
        Break;
      Sleep(250);
    end;
end;

{ Si la actualizacion no llego al final, la persona no se queda sin Vantel: se abre el que habia. }
procedure DeinitializeSetup();
var
  Exe: String;
  R: Integer;
begin
  if EsActualizacion() and not Terminado then
  begin
    Exe := ExpandConstant('{localappdata}\Programs\Vantel\vantel.exe');
    if FileExists(Exe) then
      Exec(Exe, '', '', SW_SHOWNORMAL, ewNoWait, R);
  end;
end;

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
  if CurStep = ssDone then
    Terminado := True;
  if CurStep = ssPostInstall then
    SaveStringToFile(ExpandConstant('{app}\idioma-instalador'), CodigoIdioma(), False);
end;

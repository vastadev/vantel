; Vantel - instalador (Inno Setup 6)
; Nombre de salida: Vantel-Setup.exe, el mismo que usa el boton Descargar de la web.
; Solo 64 bits, una sola version. 1.0.0: 8 idiomas (en predeterminado), se elige al instalar.
; Instala por usuario en %LOCALAPPDATA%\Programs\Vantel: no pide admin (sin UAC).

#ifndef AppVersion
#define AppVersion "2.9.1"
#endif
#ifndef ExeOrigen
#define ExeOrigen "..\target\release\vantel.exe"
#endif

[Setup]
; Las pruebas compilan con otro id (/DPrueba) para no tocar la instalacion real de este equipo.
#ifdef Prueba
AppId=VantelPruebaInstalador
DirExistsWarning=no
#else
AppId={{7F3A2C1E-9B4D-4E8F-A6C5-2D1B0E9F8A77}}
#endif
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
#ifdef Prueba
DefaultGroupName=VantelPrueba
#else
DefaultGroupName=Vantel
#endif
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\salida
OutputBaseFilename=Vantel-Setup
SetupIconFile=..\assets\logo\vantel.ico
UninstallDisplayIcon={app}\vantel.exe
; Los archivos con Check no entran en la cuenta de Inno: vantel.exe se suma aqui y el motor de PDF en su
; componente.
ExtraDiskSpaceRequired=29000000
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

[Types]
; La seleccion recomendada parte marcada, pero no obliga: los demas tipos y cada casilla quedan a la vista.
Name: "recomendada"; Description: "{cm:TipoRecomendada}"
Name: "completa"; Description: "{cm:TipoCompleta}"
Name: "minima"; Description: "{cm:TipoMinima}"
Name: "propia"; Description: "{cm:TipoPropia}"; Flags: iscustom

[Components]
; Los mismos ids que src/modulos.rs (una prueba los compara). Todas las apps son vantel.exe: marcar una
; no copia otro programa, le dice a Vantel que la ofrezca. Solo PDF trae un archivo propio.
Name: "nucleo"; Description: "{cm:CompNucleo}"; Types: recomendada completa minima propia; Flags: fixed
Name: "escritorio"; Description: "{cm:Grupo_escritorio}"; Types: recomendada completa
Name: "escritorio\dock"; Description: "{cm:M_dock}"; Types: recomendada completa
Name: "escritorio\notch"; Description: "{cm:M_notch}"; Types: completa
Name: "escritorio\inicio"; Description: "{cm:M_inicio}"; Types: recomendada completa
Name: "escritorio\buscador"; Description: "{cm:M_buscador}"; Types: recomendada completa
Name: "escritorio\fondos"; Description: "{cm:M_fondos}"; Types: completa
Name: "productividad"; Description: "{cm:Grupo_productividad}"; Types: recomendada completa
Name: "productividad\archivos"; Description: "{cm:M_archivos}"; Types: recomendada completa
Name: "productividad\notas"; Description: "{cm:M_notas}"; Types: recomendada completa
Name: "productividad\pdf"; Description: "{cm:M_pdf}"; Types: recomendada completa; ExtraDiskSpaceRequired: 8210000
Name: "productividad\mail"; Description: "{cm:M_mail}"; Types: completa
Name: "productividad\portapapeles"; Description: "{cm:M_portapapeles}"; Types: recomendada completa
Name: "productividad\recorte"; Description: "{cm:M_recorte}"; Types: recomendada completa
Name: "multimedia"; Description: "{cm:Grupo_multimedia}"; Types: recomendada completa
Name: "multimedia\imagenes"; Description: "{cm:M_imagenes}"; Types: recomendada completa
Name: "multimedia\musica"; Description: "{cm:M_musica}"; Types: completa
Name: "multimedia\video"; Description: "{cm:M_video}"; Types: completa
Name: "multimedia\descargas"; Description: "{cm:M_descargas}"; Types: completa
Name: "sistema"; Description: "{cm:Grupo_sistema}"; Types: recomendada completa
Name: "sistema\monitor"; Description: "{cm:M_monitor}"; Types: recomendada completa
Name: "sistema\actualizador"; Description: "{cm:M_actualizador}"; Types: completa
Name: "sistema\desinstalador"; Description: "{cm:M_desinstalador}"; Types: completa

[Tasks]
Name: "autoinicio"; Description: "{cm:TareaAuto}"; GroupDescription: "{cm:GrupoAuto}"; Flags: checkedonce
; el acceso del escritorio es una opcion aparte (antes dependia del autoinicio).
Name: "escritorio"; Description: "{cm:TareaEscritorio}"; GroupDescription: "{cm:GrupoAccesos}"; Flags: checkedonce
Name: "autoact"; Description: "{cm:TareaAutoAct}"; GroupDescription: "{cm:GrupoAuto}"; Flags: checkedonce
; Sin "checkedonce": si no, saldria desmarcada para quien actualiza y perderia su clima.
Name: "ubicacion"; Description: "{cm:TareaUbicacion}"; GroupDescription: "{cm:GrupoPrivacidad}"

[Files]
Source: "{#ExeOrigen}"; DestDir: "{app}"; Flags: ignoreversion; Check: not SoloMotor
; Va dos veces: con el componente (asi el instalador muestra lo que ocupa) y sin el, para ponerlo al dia
; cuando la app se agrego despues desde Ajustes.
; Motor de Vantel PDF (PDFium, licencia BSD) y sus licencias. El CI lo baja con version y SHA-256 fijos.
Source: "..\vendor\pdfium\pdfium.dll"; DestDir: "{app}"; Components: productividad\pdf; Flags: ignoreversion; Check: QuiereMotor
Source: "..\vendor\pdfium\pdfium.dll"; DestDir: "{app}"; Components: not productividad\pdf; Flags: ignoreversion; Check: QuiereMotor
Source: "..\vendor\pdfium\LICENCIAS-PDFIUM.txt"; DestDir: "{app}"; Components: productividad\pdf; Flags: ignoreversion; Check: QuiereMotor
Source: "..\vendor\pdfium\LICENCIAS-PDFIUM.txt"; DestDir: "{app}"; Components: not productividad\pdf; Flags: ignoreversion; Check: QuiereMotor
; Si la casilla de actualizaciones automaticas viene desmarcada, la app parte con ellas apagadas.
Source: "flags\sin-autoact.txt"; DestDir: "{app}"; DestName: "sin-actualizaciones-auto"; Flags: ignoreversion; Check: SinAutoAct
; Igual con la ubicacion aproximada del clima. Solo cuando la persona ve la casilla: una actualizacion
; silenciosa no cambia lo que haya elegido despues en Ajustes.
Source: "flags\sin-ubicacion.txt"; DestDir: "{app}"; DestName: "sin-ubicacion"; Flags: ignoreversion; Check: SinUbicacion

[Icons]
Name: "{group}\Vantel"; Filename: "{app}\vantel.exe"; IconFilename: "{app}\vantel.exe"; Check: not SoloMotor
Name: "{group}\{cm:AccesoConfigurar}"; Filename: "{app}\vantel.exe"; Parameters: "--configurar"; Check: not SoloMotor
Name: "{group}\{cm:AccesoDesinstalar}"; Filename: "{uninstallexe}"; Check: not SoloMotor
Name: "{autodesktop}\Vantel"; Filename: "{app}\vantel.exe"; Tasks: escritorio; Check: not SoloMotor

#ifndef Prueba
[Registry]
; Autoinicio con Windows (opcion recomendada, marcada de fabrica; se apaga en Configurar).
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Vantel"; ValueData: """{app}\vantel.exe"""; Tasks: autoinicio; Flags: uninsdeletevalue; Check: not SoloMotor
#endif

[Run]
Filename: "{app}\vantel.exe"; Description: "{cm:AbrirAhora}"; Flags: nowait postinstall skipifsilent
; Actualizacion pedida desde Vantel: se vuelve a abrir solo.
Filename: "{app}\vantel.exe"; Flags: nowait; Check: EsActualizacion

#ifndef Prueba
[UninstallRun]
; Antes de quitar los archivos: Vantel cierra su guardian, su barra y sus apps (--cerrar) para que el
; exe no quede en uso, y despues apaga el autoinicio y devuelve la barra de Windows
; (tambien sirve de rescate: vantel.exe --restaurar).
; antes llevaba "skipifnotsilent", que saltaba este paso
; justo en la desinstalacion normal (no silenciosa) desde Configuracion de Windows.
Filename: "{app}\vantel.exe"; Parameters: "--cerrar"; RunOnceId: "cerrar_vantel"; Flags: waituntilterminated
Filename: "{app}\vantel.exe"; Parameters: "--restaurar"; RunOnceId: "restaurar_barra"; Flags: waituntilterminated
#endif

[InstallDelete]
; Reinstalar con la casilla marcada quita la marca de "actualizaciones automaticas apagadas".
Type: files; Name: "{app}\sin-actualizaciones-auto"; Check: ConAutoAct
Type: files; Name: "{app}\sin-ubicacion"; Check: not SoloMotor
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
english.SelectComponentsLabel2=You can add or remove any of these later in Vantel Settings > Applications. All the apps share one program, so adding one takes almost no space.
spanish.SelectComponentsLabel2=Todo esto se puede agregar o quitar después en Vantel Ajustes > Aplicaciones. Las apps comparten un solo programa: sumar una casi no ocupa espacio.
brazilianportuguese.SelectComponentsLabel2=Tudo isto pode ser adicionado ou removido depois em Vantel Configurações > Aplicativos. Os apps compartilham um só programa: adicionar um quase não ocupa espaço.
chinesesimplified.SelectComponentsLabel2=以后可以在“Vantel 设置 > 应用”中添加或移除。所有应用共用一个程序，多装一个几乎不占空间。
russian.SelectComponentsLabel2=Всё это можно добавить или убрать позже в «Vantel Настройки > Приложения». Приложения используют одну программу, поэтому почти не занимают места.
german.SelectComponentsLabel2=Alles lässt sich später unter Vantel Einstellungen > Apps hinzufügen oder entfernen. Die Apps teilen sich ein Programm und brauchen kaum Platz.
french.SelectComponentsLabel2=Tout peut être ajouté ou retiré plus tard dans Vantel Paramètres > Applications. Les applications partagent un seul programme et ne prennent presque pas de place.
japanese.SelectComponentsLabel2=これらは後から「Vantel 設定 > アプリ」で追加や削除ができます。アプリは一つのプログラムを共有するため、ほとんど容量を使いません。
; La bienvenida cuenta lo que trae. En cada version grande se cambia junto con el recorrido.
english.WelcomeLabel1=Vantel 2 for Windows
english.WelcomeLabel2=A top bar, a dock and eleven apps that work together:%n%n•  Notch with controls, agenda and music%n•  File explorer with tabs and instant search%n•  Screenshots and screen recording%n•  Downloads, video and music%n•  PDF, notes and file conversion%n•  Task manager, updater and uninstaller%n%nWhen it finishes, Vantel opens with a short tour.
spanish.WelcomeLabel1=Vantel 2 para Windows
spanish.WelcomeLabel2=Una barra, un dock y once apps que trabajan juntas:%n%n•  Notch con controles, agenda y música%n•  Explorador con pestañas y búsqueda al instante%n•  Captura y grabación de pantalla%n•  Descargas, video y música%n•  PDF, notas y conversión de archivos%n•  Tareas, actualizador y desinstalador%n%nAl terminar, Vantel se abre con un recorrido corto.
brazilianportuguese.WelcomeLabel1=Vantel 2 para Windows
brazilianportuguese.WelcomeLabel2=Uma barra, um dock e onze apps que trabalham juntos:%n%n•  Notch com controles, agenda e música%n•  Explorador com abas e busca instantânea%n•  Captura e gravação de tela%n•  Downloads, vídeo e música%n•  PDF, notas e conversão de arquivos%n•  Tarefas, atualizador e desinstalador%n%nAo terminar, o Vantel abre com um tour rápido.
chinesesimplified.WelcomeLabel1=适用于 Windows 的 Vantel 2
chinesesimplified.WelcomeLabel2=一个顶栏、一个程序坞和十一个协同工作的应用：%n%n•  刘海：控制、日程和音乐%n•  带标签页和即时搜索的文件管理器%n•  截图和录屏%n•  下载、视频和音乐%n•  PDF、笔记和文件转换%n•  任务管理、更新和卸载%n%n安装完成后，Vantel 会打开一个简短导览。
russian.WelcomeLabel1=Vantel 2 для Windows
russian.WelcomeLabel2=Панель, док и одиннадцать приложений, которые работают вместе:%n%n•  Нотч с управлением, планами и музыкой%n•  Проводник с вкладками и мгновенным поиском%n•  Снимки и запись экрана%n•  Загрузки, видео и музыка%n•  PDF, заметки и преобразование файлов%n•  Задачи, обновление и удаление программ%n%nПосле установки Vantel откроется с коротким обзором.
german.WelcomeLabel1=Vantel 2 für Windows
german.WelcomeLabel2=Eine Leiste, ein Dock und elf Apps, die zusammenarbeiten:%n%n•  Notch mit Steuerung, Agenda und Musik%n•  Explorer mit Tabs und Sofortsuche%n•  Bildschirmfotos und -aufnahmen%n•  Downloads, Video und Musik%n•  PDF, Notizen und Dateiumwandlung%n•  Task-Manager, Updater und Deinstaller%n%nDanach öffnet sich Vantel mit einem kurzen Rundgang.
french.WelcomeLabel1=Vantel 2 pour Windows
french.WelcomeLabel2=Une barre, un dock et onze applications qui travaillent ensemble :%n%n•  Notch avec contrôles, agenda et musique%n•  Explorateur à onglets et recherche instantanée%n•  Captures et enregistrement d'écran%n•  Téléchargements, vidéo et musique%n•  PDF, notes et conversion de fichiers%n•  Tâches, mises à jour et désinstallation%n%nÀ la fin, Vantel s'ouvre avec une courte visite.
japanese.WelcomeLabel1=Windows 用 Vantel 2
japanese.WelcomeLabel2=バー、ドック、そして連携する 11 個のアプリ：%n%n•  操作、予定、音楽をまとめたノッチ%n•  タブと瞬時検索のエクスプローラー%n•  画面の撮影と録画%n•  ダウンロード、動画、音楽%n•  PDF、メモ、ファイル変換%n•  タスク管理、更新、アンインストール%n%n完了すると、Vantel が短いツアーとともに開きます。

[CustomMessages]
english.TipoRecomendada=Recommended
english.TipoCompleta=Everything
english.TipoMinima=Only the bar
english.TipoPropia=Choose what to install
english.CompNucleo=Vantel: bar, widgets and settings (required)
english.Grupo_escritorio=Desktop experience
english.Grupo_productividad=Files and productivity
english.Grupo_multimedia=Media
english.Grupo_sistema=System
english.M_dock=Dock: your apps at the bottom of the screen
english.M_notch=Notch: controls, agenda and music at the top
english.M_inicio=Start menu on the Windows key
english.M_buscador=Search: apps, files and math with Alt + Space
english.M_fondos=Animated wallpapers
english.M_archivos=Vantel Files: explorer, archives and conversion
english.M_notas=Vantel Notes: tabbed notepad with Markdown
english.M_pdf=Vantel PDF: read, edit, sign and merge
english.M_mail=Vantel Mail: all your accounts in one inbox
english.M_portapapeles=Clipboard history, stored on this PC
english.M_recorte=Screenshots and screen recording
english.M_imagenes=Vantel Images: photo viewer
english.M_musica=Vantel Music: library, lyrics and radio
english.M_video=Vantel Video: player with subtitles
english.M_descargas=Vantel Downloads: files, torrents and cloud
english.M_monitor=Vantel Monitor: processes and performance
english.M_actualizador=Vantel Updater: keep your programs up to date
english.M_desinstalador=Vantel Uninstaller: remove programs and leftovers
spanish.TipoRecomendada=Recomendada
spanish.TipoCompleta=Todo
spanish.TipoMinima=Solo la barra
spanish.TipoPropia=Elegir qué instalar
spanish.CompNucleo=Vantel: barra, widgets y ajustes (necesario)
spanish.Grupo_escritorio=Experiencia de escritorio
spanish.Grupo_productividad=Archivos y productividad
spanish.Grupo_multimedia=Multimedia
spanish.Grupo_sistema=Sistema
spanish.M_dock=Dock: tus apps abajo de la pantalla
spanish.M_notch=Notch: controles, agenda y música arriba
spanish.M_inicio=Menú Inicio con la tecla Windows
spanish.M_buscador=Buscador: apps, archivos y cuentas con Alt + Espacio
spanish.M_fondos=Fondos animados
spanish.M_archivos=Vantel Archivos: explorador, comprimidos y conversión
spanish.M_notas=Vantel Notas: bloc de notas con pestañas y Markdown
spanish.M_pdf=Vantel PDF: lee, edita, firma y une
spanish.M_mail=Vantel Mail: todas tus cuentas en una bandeja
spanish.M_portapapeles=Historial del portapapeles, guardado en este PC
spanish.M_recorte=Capturas y grabación de pantalla
spanish.M_imagenes=Vantel Imágenes: visor de fotos
spanish.M_musica=Vantel Música: biblioteca, letras y radio
spanish.M_video=Vantel Video: reproductor con subtítulos
spanish.M_descargas=Vantel Descargas: archivos, torrents y nube
spanish.M_monitor=Vantel Monitor: procesos y rendimiento
spanish.M_actualizador=Vantel Actualizador: tus programas al día
spanish.M_desinstalador=Vantel Desinstalador: quita programas y sus restos
brazilianportuguese.TipoRecomendada=Recomendada
brazilianportuguese.TipoCompleta=Tudo
brazilianportuguese.TipoMinima=Só a barra
brazilianportuguese.TipoPropia=Escolher o que instalar
brazilianportuguese.CompNucleo=Vantel: barra, widgets e configurações (obrigatório)
brazilianportuguese.Grupo_escritorio=Experiência de área de trabalho
brazilianportuguese.Grupo_productividad=Arquivos e produtividade
brazilianportuguese.Grupo_multimedia=Multimídia
brazilianportuguese.Grupo_sistema=Sistema
brazilianportuguese.M_dock=Dock: seus apps na parte de baixo da tela
brazilianportuguese.M_notch=Notch: controles, agenda e música no topo
brazilianportuguese.M_inicio=Menu Iniciar com a tecla Windows
brazilianportuguese.M_buscador=Busca: apps, arquivos e contas com Alt + Espaço
brazilianportuguese.M_fondos=Papéis de parede animados
brazilianportuguese.M_archivos=Vantel Arquivos: explorador, compactados e conversão
brazilianportuguese.M_notas=Vantel Notas: bloco de notas com abas e Markdown
brazilianportuguese.M_pdf=Vantel PDF: leia, edite, assine e una
brazilianportuguese.M_mail=Vantel Mail: todas as suas contas em uma caixa
brazilianportuguese.M_portapapeles=Histórico da área de transferência, salvo neste PC
brazilianportuguese.M_recorte=Capturas e gravação de tela
brazilianportuguese.M_imagenes=Vantel Imagens: visualizador de fotos
brazilianportuguese.M_musica=Vantel Música: biblioteca, letras e rádio
brazilianportuguese.M_video=Vantel Vídeo: reprodutor com legendas
brazilianportuguese.M_descargas=Vantel Downloads: arquivos, torrents e nuvem
brazilianportuguese.M_monitor=Vantel Monitor: processos e desempenho
brazilianportuguese.M_actualizador=Vantel Atualizador: seus programas em dia
brazilianportuguese.M_desinstalador=Vantel Desinstalador: remove programas e restos
chinesesimplified.TipoRecomendada=推荐
chinesesimplified.TipoCompleta=全部
chinesesimplified.TipoMinima=仅顶栏
chinesesimplified.TipoPropia=选择要安装的内容
chinesesimplified.CompNucleo=Vantel：顶栏、小组件和设置（必需）
chinesesimplified.Grupo_escritorio=桌面体验
chinesesimplified.Grupo_productividad=文件与效率
chinesesimplified.Grupo_multimedia=多媒体
chinesesimplified.Grupo_sistema=系统
chinesesimplified.M_dock=程序坞：屏幕底部的应用
chinesesimplified.M_notch=刘海：顶部的控制、日程和音乐
chinesesimplified.M_inicio=Windows 键打开开始菜单
chinesesimplified.M_buscador=搜索：Alt + 空格查找应用、文件和计算
chinesesimplified.M_fondos=动态壁纸
chinesesimplified.M_archivos=Vantel 文件：管理器、压缩和转换
chinesesimplified.M_notas=Vantel 笔记：带标签页和 Markdown 的记事本
chinesesimplified.M_pdf=Vantel PDF：阅读、编辑、签名和合并
chinesesimplified.M_mail=Vantel 邮件：所有账户集中在一个收件箱
chinesesimplified.M_portapapeles=剪贴板历史，保存在本机
chinesesimplified.M_recorte=截图和录屏
chinesesimplified.M_imagenes=Vantel 图片：照片查看器
chinesesimplified.M_musica=Vantel 音乐：曲库、歌词和电台
chinesesimplified.M_video=Vantel 视频：支持字幕的播放器
chinesesimplified.M_descargas=Vantel 下载：文件、种子和云盘
chinesesimplified.M_monitor=Vantel 监视器：进程和性能
chinesesimplified.M_actualizador=Vantel 更新器：保持程序最新
chinesesimplified.M_desinstalador=Vantel 卸载器：清除程序及残留
russian.TipoRecomendada=Рекомендуемая
russian.TipoCompleta=Всё
russian.TipoMinima=Только панель
russian.TipoPropia=Выбрать компоненты
russian.CompNucleo=Vantel: панель, виджеты и настройки (обязательно)
russian.Grupo_escritorio=Рабочий стол
russian.Grupo_productividad=Файлы и работа
russian.Grupo_multimedia=Мультимедиа
russian.Grupo_sistema=Система
russian.M_dock=Док: приложения внизу экрана
russian.M_notch=Нотч: управление, планы и музыка сверху
russian.M_inicio=Меню «Пуск» по клавише Windows
russian.M_buscador=Поиск: приложения, файлы и вычисления по Alt + Пробел
russian.M_fondos=Анимированные обои
russian.M_archivos=Vantel Файлы: проводник, архивы и преобразование
russian.M_notas=Vantel Заметки: блокнот с вкладками и Markdown
russian.M_pdf=Vantel PDF: чтение, правка, подпись и объединение
russian.M_mail=Vantel Почта: все ящики в одном месте
russian.M_portapapeles=История буфера обмена, хранится на этом ПК
russian.M_recorte=Снимки и запись экрана
russian.M_imagenes=Vantel Изображения: просмотр фото
russian.M_musica=Vantel Музыка: медиатека, тексты и радио
russian.M_video=Vantel Видео: плеер с субтитрами
russian.M_descargas=Vantel Загрузки: файлы, торренты и облако
russian.M_monitor=Vantel Монитор: процессы и производительность
russian.M_actualizador=Vantel Обновления: свежие версии программ
russian.M_desinstalador=Vantel Удаление: программы и их остатки
german.TipoRecomendada=Empfohlen
german.TipoCompleta=Alles
german.TipoMinima=Nur die Leiste
german.TipoPropia=Selbst auswählen
german.CompNucleo=Vantel: Leiste, Widgets und Einstellungen (erforderlich)
german.Grupo_escritorio=Desktop
german.Grupo_productividad=Dateien und Produktivität
german.Grupo_multimedia=Medien
german.Grupo_sistema=System
german.M_dock=Dock: deine Apps am unteren Bildschirmrand
german.M_notch=Notch: Steuerung, Agenda und Musik oben
german.M_inicio=Startmenü auf der Windows-Taste
german.M_buscador=Suche: Apps, Dateien und Rechnen mit Alt + Leertaste
german.M_fondos=Animierte Hintergründe
german.M_archivos=Vantel Dateien: Explorer, Archive und Umwandlung
german.M_notas=Vantel Notizen: Editor mit Tabs und Markdown
german.M_pdf=Vantel PDF: lesen, bearbeiten, signieren, zusammenfügen
german.M_mail=Vantel Mail: alle Konten in einem Posteingang
german.M_portapapeles=Zwischenablageverlauf, auf diesem PC gespeichert
german.M_recorte=Bildschirmfotos und -aufnahmen
german.M_imagenes=Vantel Bilder: Fotobetrachter
german.M_musica=Vantel Musik: Bibliothek, Songtexte und Radio
german.M_video=Vantel Video: Player mit Untertiteln
german.M_descargas=Vantel Downloads: Dateien, Torrents und Cloud
german.M_monitor=Vantel Monitor: Prozesse und Leistung
german.M_actualizador=Vantel Updater: deine Programme aktuell halten
german.M_desinstalador=Vantel Deinstaller: Programme samt Resten entfernen
french.TipoRecomendada=Recommandée
french.TipoCompleta=Tout
french.TipoMinima=La barre uniquement
french.TipoPropia=Choisir quoi installer
french.CompNucleo=Vantel : barre, widgets et paramètres (obligatoire)
french.Grupo_escritorio=Expérience de bureau
french.Grupo_productividad=Fichiers et productivité
french.Grupo_multimedia=Multimédia
french.Grupo_sistema=Système
french.M_dock=Dock : vos applications en bas de l'écran
french.M_notch=Notch : contrôles, agenda et musique en haut
french.M_inicio=Menu Démarrer avec la touche Windows
french.M_buscador=Recherche : applis, fichiers et calculs avec Alt + Espace
french.M_fondos=Fonds d'écran animés
french.M_archivos=Vantel Fichiers : explorateur, archives et conversion
french.M_notas=Vantel Notes : bloc-notes à onglets et Markdown
french.M_pdf=Vantel PDF : lire, modifier, signer et fusionner
french.M_mail=Vantel Mail : tous vos comptes dans une seule boîte
french.M_portapapeles=Historique du presse-papiers, conservé sur ce PC
french.M_recorte=Captures et enregistrement d'écran
french.M_imagenes=Vantel Images : visionneuse de photos
french.M_musica=Vantel Musique : bibliothèque, paroles et radio
french.M_video=Vantel Vidéo : lecteur avec sous-titres
french.M_descargas=Vantel Téléchargements : fichiers, torrents et cloud
french.M_monitor=Vantel Moniteur : processus et performances
french.M_actualizador=Vantel Mises à jour : vos programmes à jour
french.M_desinstalador=Vantel Désinstalleur : supprime programmes et résidus
japanese.TipoRecomendada=おすすめ
japanese.TipoCompleta=すべて
japanese.TipoMinima=バーのみ
japanese.TipoPropia=インストールするものを選ぶ
japanese.CompNucleo=Vantel：バー、ウィジェット、設定（必須）
japanese.Grupo_escritorio=デスクトップ
japanese.Grupo_productividad=ファイルと生産性
japanese.Grupo_multimedia=メディア
japanese.Grupo_sistema=システム
japanese.M_dock=ドック：画面下部のアプリ
japanese.M_notch=ノッチ：上部に操作、予定、音楽
japanese.M_inicio=Windows キーでスタートメニュー
japanese.M_buscador=検索：Alt + Space でアプリ、ファイル、計算
japanese.M_fondos=動く壁紙
japanese.M_archivos=Vantel ファイル：エクスプローラー、圧縮、変換
japanese.M_notas=Vantel ノート：タブと Markdown のメモ帳
japanese.M_pdf=Vantel PDF：閲覧、編集、署名、結合
japanese.M_mail=Vantel メール：すべてのアカウントを一つの受信箱に
japanese.M_portapapeles=クリップボード履歴（この PC に保存）
japanese.M_recorte=画面の撮影と録画
japanese.M_imagenes=Vantel 画像：写真ビューアー
japanese.M_musica=Vantel ミュージック：ライブラリ、歌詞、ラジオ
japanese.M_video=Vantel ビデオ：字幕対応プレーヤー
japanese.M_descargas=Vantel ダウンロード：ファイル、トレント、クラウド
japanese.M_monitor=Vantel モニター：プロセスとパフォーマンス
japanese.M_actualizador=Vantel アップデーター：プログラムを最新に
japanese.M_desinstalador=Vantel アンインストーラー：プログラムと残りを削除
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
  Terminado, EquipoNuevo, DesdeAntes: Boolean;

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

function Parametro(P: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), P) = 0 then
      Result := True;
end;

{ Vantel abrio el instalador solo para traer el motor de PDF (src/modulos.rs, motor::instalar): copia
  ese archivo y nada mas. }
function SoloMotor(): Boolean;
begin
  Result := Parametro('/SOLOMOTOR');
end;

{ La persona ve las paginas y elige. En una actualizacion silenciosa manda lo que ya hay: las apps se
  agregan y se quitan tambien desde Ajustes, y el instalador no se entera de eso. }
function Pregunta(): Boolean;
begin
  Result := not WizardSilent and not EsActualizacion();
end;

function QuiereMotor(): Boolean;
begin
  if SoloMotor() then
    Result := True
  else if Pregunta() then
    Result := WizardIsComponentSelected('productividad\pdf')
  else
    { Instalacion silenciosa en un equipo sin Vantel: lo que digan los componentes. (EquipoNuevo se mira
      antes de copiar nada: a esta altura vantel.exe ya puede estar puesto.) }
    Result := FileExists(ExpandConstant('{app}\pdfium.dll')) or
      (EquipoNuevo and WizardIsComponentSelected('productividad\pdf'));
end;

function SinAutoAct(): Boolean;
begin
  Result := not SoloMotor() and not WizardIsTaskSelected('autoact');
end;

function ConAutoAct(): Boolean;
begin
  Result := not SoloMotor() and WizardIsTaskSelected('autoact');
end;

{ Los modulos, con su grupo delante, en el mismo orden que src/modulos.rs. }
function Modulo(I: Integer; var Grupo: String): String;
begin
  Result := '';
  case I of
    0: begin Grupo := 'escritorio'; Result := 'dock'; end;
    1: begin Grupo := 'escritorio'; Result := 'notch'; end;
    2: begin Grupo := 'escritorio'; Result := 'inicio'; end;
    3: begin Grupo := 'escritorio'; Result := 'buscador'; end;
    4: begin Grupo := 'escritorio'; Result := 'fondos'; end;
    5: begin Grupo := 'productividad'; Result := 'archivos'; end;
    6: begin Grupo := 'productividad'; Result := 'notas'; end;
    7: begin Grupo := 'productividad'; Result := 'pdf'; end;
    8: begin Grupo := 'productividad'; Result := 'mail'; end;
    9: begin Grupo := 'productividad'; Result := 'portapapeles'; end;
    10: begin Grupo := 'productividad'; Result := 'recorte'; end;
    11: begin Grupo := 'multimedia'; Result := 'imagenes'; end;
    12: begin Grupo := 'multimedia'; Result := 'musica'; end;
    13: begin Grupo := 'multimedia'; Result := 'video'; end;
    14: begin Grupo := 'multimedia'; Result := 'descargas'; end;
    15: begin Grupo := 'sistema'; Result := 'monitor'; end;
    16: begin Grupo := 'sistema'; Result := 'actualizador'; end;
    17: begin Grupo := 'sistema'; Result := 'desinstalador'; end;
  end;
end;

{ Los que quedaron marcados, separados por comas. }
function Elegidos(): String;
var
  I: Integer;
  G, M: String;
begin
  { No se sabe cuales funciones (dock, notch...) usaba: las que sigan marcadas quedan como estaban. }
  if DesdeAntes then Result := 'conservar';
  I := 0;
  M := Modulo(I, G);
  while M <> '' do
  begin
    if WizardIsComponentSelected(G + '\' + M) then
    begin
      if Result <> '' then Result := Result + ',';
      Result := Result + M;
    end;
    I := I + 1;
    M := Modulo(I, G);
  end;
end;

{ Donde esta instalado Vantel. En la compilacion de prueba, donde diga /DIR. }
function CarpetaDeHoy(): String;
begin
#ifdef Prueba
  Result := ExpandConstant('{param:DIR}');
#else
  Result := ExpandConstant('{localappdata}\Programs\Vantel');
#endif
end;

{ Al reinstalar encima, las casillas parten como esta Vantel hoy (lo anota la app en modulos-actuales). }
procedure MarcarActuales();
var
  I: Integer;
  G, M, Lista: String;
  A: AnsiString;
begin
  Lista := '';
  if LoadStringFromFile(CarpetaDeHoy() + '\modulos-actuales', A) then
    Lista := ',' + String(A) + ','
  else if FileExists(CarpetaDeHoy() + '\vantel.exe') then
    { Una version anterior a la 2.6, que traia todo: parte con todo marcado, para que «Siguiente» no le
      quite nada a nadie. }
    DesdeAntes := True
  else
    Exit;
  I := 0;
  M := Modulo(I, G);
  while M <> '' do
  begin
    if DesdeAntes or (Pos(',' + M + ',', Lista) > 0) then
      WizardSelectComponents(G + '\' + M)
    else
      WizardSelectComponents('!' + G + '\' + M);
    I := I + 1;
    M := Modulo(I, G);
  end;
  { No es ninguna de las selecciones hechas: el ultimo tipo es «Elegir que instalar». }
  WizardForm.TypesCombo.ItemIndex := WizardForm.TypesCombo.Items.Count - 1;
end;

procedure InitializeWizard();
begin
  if Pregunta() then
    MarcarActuales();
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
  if CurStep = ssInstall then
    EquipoNuevo := not FileExists(ExpandConstant('{app}\vantel.exe'));
  if CurStep = ssDone then
    Terminado := True;
  if CurStep = ssPostInstall then
  begin
    if not SoloMotor() then
      SaveStringToFile(ExpandConstant('{app}\idioma-instalador'), CodigoIdioma(), False);
    { Solo si se vio la pagina, o en un equipo nuevo: una actualizacion no cambia lo elegido. }
    if not SoloMotor() and (Pregunta() or EquipoNuevo) then
      SaveStringToFile(ExpandConstant('{app}\modulos-instalador'), Elegidos(), False);
  end;
end;

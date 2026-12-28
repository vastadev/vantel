# Auditoría completa (2.9.1)

Hecha el 2026-12-26 sobre la rama `version-2.9.0`. Responde dos preguntas: qué está mal o a medias en lo
que ya existe, y qué tienen las apps parecidas que Vantel todavía no tiene. No se cambió código.

**Cómo se hizo**

- Lectura del código de cada pieza, no solo del README.
- Pruebas: 324 en total, 25 son manuales. Se anotó que las otras 299 pasaban, pero **las de PDF no estaban
  corriendo** y se contaron igual (corregido en la 2.10; de paso salió un error: los formularios no se veían). `cargo clippy` no da
  errores y deja unas 250 advertencias.
- Imágenes del notch (5 temas), barra, dock y ventanas egui, generadas con las pruebas `foto_*`. Archivos,
  PDF, Notas, Video e Imágenes se revisaron solo por código.
- «No tiene» significa que se buscó en `src` y no apareció.
- Lo de las otras apps sale de sus páginas (enlaces al final). Lo marcado con * es conocimiento general,
  sin comprobar en esta auditoría.
- Sin probar: Windows 10, lector de pantalla, consumo de memoria y batería.

## Estado en la 2.10.0

Los errores de la sección 1 quedaron así:

| # | Estado |
| --- | --- |
| 1, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17 | Arreglados. Del 11 se hizo la posición del dock; las otras opciones guardadas siguen sin efecto |
| 2 y 3 | Por decisión del autor no se tocó código para Windows 10: los textos dicen que Vantel es para Windows 11 y que en 10 podría funcionar. Los símbolos ya no dependen de una fuente de Windows, así que el 3 debería quedar resuelto; falta verlo en un equipo real |
| 4 | Hecho: los programas de UI Automation leen la barra, el notch, el dock, Inicio, el buscador y las apps. Falta la captura de pantalla |
| 10 | Pendiente: las pruebas siguen corriendo solo al publicar |

De la sección 2 se hizo casi todo en Notch, Barra, Dock, Buscador, Íconos, Archivos, PDF, Imágenes, Música,
Video, Mail, Descargas y Capturas. Lo que no:

- **Necesita algo del autor:** publicar la extensión en las tiendas de Chrome, Edge y Firefox; registrar Vantel en
  Microsoft para Exchange; contactos de Google (exige otra verificación); clave de Last.fm y de OpenSubtitles.
- **Archivos:** FTP y SFTP, enviar por la red, atajos editables, límite de velocidad, vista previa de audio y
  video, reglas automáticas. Solo se cambian por dentro ZIP y CBZ, no 7z.
- **PDF:** EPUB, MOBI, DjVu y XPS.
- **Video:** subtítulos de imagen (PGS, VobSub), estilos de ASS y formatos que Windows no lee.
- **Mail:** correo cifrado e importar mbox.
- **Notch:** responder desde un aviso. Windows no entrega los botones de los avisos a otros programas.
- **Íconos y temas:** paquetes de íconos para el dock, tema por hora, galería de temas y fondo por monitor.

## 1. Errores y cosas a medias

| # | Prioridad | Qué pasa | Dónde |
| --- | --- | --- | --- |
| 1 | Alta | Las notas rápidas y los pendientes se guardan con `fs::write` directo. Si se corta la luz justo ahí, el archivo queda a medias, se lee como lista vacía y el siguiente guardado borra todo. Es el mismo problema que `config.toml` tenía hasta la 2.6; ya existe `escribir_entero` | `src/notas.rs:37` |
| 2 | Alta | Vantel Archivos no abre en Windows 10, y el README ofrece Vantel para Windows 10 y 11 sin decirlo | `src/explorador/mod.rs:13`, `README.md:14` |
| 3 | Alta | En Windows 10 los botones de PDF, Notas, Video, Imágenes, menús y buscador pueden verse como cuadros: usan «Segoe Fluent Icons», que viene con Windows 11, sin reemplazo. Ajustes sí tiene uno (`segmdl2.ttf`). Falta confirmarlo en un equipo real | `src/pdf/mod.rs:72`, `src/editor/ventana.rs:44`, `src/video/mod.rs:51`, `src/visor.rs:41`, `src/menu.rs:181`, `src/buscador.rs:315` |
| 4 | Alta | Barra, notch, dock, menú Inicio, buscador, Archivos, PDF, Notas, Video e Imágenes no le dicen nada a un lector de pantalla: no hay UI Automation. Las ventanas egui sí (accesskit) | todo lo dibujado con Direct2D |
| 5 | Media | Cada vez que se abre el menú Inicio, el buscador o el lanzador se recorren de nuevo todos los discos fijos, sin espera mínima ni prioridad baja. Y lo creado después de ese recorrido no aparece hasta la siguiente vez | `src/indice.rs:553` |
| 6 | Media | La sesión de Google Calendar sigue sin cifrar (pendiente desde la 2.6). Mail ya usa DPAPI | `src/google.rs:195` |
| 7 | Media | La ubicación por IP viaja por `http://`, sin cifrar. La política de privacidad lo dice, pero se puede evitar | `src/clima.rs:68` |
| 8 | Media | `SECURITY.md` dice que no hay tareas programadas, y Mail crea dos | `SECURITY.md:31`, `src/mail/avisos.rs:25` |
| 9 | Media | Faltan los textos de licencia de Phosphor, Lucide, Tabler, Material y Fluent (solo están los de Bootstrap y MingCute). El README dice que están en esa carpeta | `assets/iconos/licencias` |
| 10 | Media | Las pruebas corren solo al publicar. Un cambio o un pull request no las pasa | `.github/workflows/release.yml` |
| 11 | Baja | Opciones del dock que se guardan y no hacen nada: posición (izquierda o derecha), alineación, nombres, agrupar, botón Inicio, reloj y bandeja | `src/config.rs:997` y siguientes |
| 12 | Baja | Decimales mezclados en español: Monitor muestra «4.7 %» junto a «2,1 GB»; Archivos y Espacio usan siempre punto | `src/tareas.rs:1015`, `src/explorador/datos.rs:145` |
| 13 | Baja | La cuenta regresiva de fábrica apunta a «Año nuevo 2027-01-01» fijo. Desde el 1 de enero dirá «¡Llegó!» para siempre | `src/config.rs`, `src/main.rs:1502` |
| 14 | Baja | En la pestaña «Más» del notch, CPU, gráfica y memoria muestran solo «37 %», «58 %», «46 %», sin nombre | `src/notch_vistas.rs:750` |
| 15 | Baja | Un equipo sin Wi-Fi o sin Bluetooth muestra «Desactivado» en vez de «No disponible» | `src/notch_vistas.rs:426` |
| 16 | Baja | «Solo música» deja pasar videos largos de YouTube: aparecen en el notch como si fueran canciones | opción `solo_musica` |
| 17 | Baja | Estante, usos del menú Inicio, notificaciones, posiciones de PDF y de Video y la sesión de Google también se escriben sin protección. Se pierde menos, pero el arreglo es el mismo | `src/estante.rs:146`, `src/menu_inicio.rs:513`, `src/notificaciones.rs:123`, `src/pdf/mod.rs:265`, `src/video/mod.rs:458` |

Sigue abierto de la 2.6: firma del instalador (SignPath), archivos de más de 4.000 líneas (`main.rs`,
`ajustes.rs`, `desplegables.rs`) y advertencias de `clippy`.

## 2. Qué falta, pieza por pieza

Tamaño del trabajo: **S** chico, **M** mediano, **L** grande.

### Notch

Referentes: boring.notch, Atoll, HyperIsland (RustyFiles).

Ya tiene: controles, música, avisos, agenda, ventanas, Bluetooth, portapapeles, estante, temporizador en
vivo, batería al cargar, volumen y brillo propios.

| Falta | Tamaño |
| --- | --- |
| Avance en vivo de lo que hace Vantel: descargas, copias, conversiones, grabación | M |
| Aviso de que una app está usando la cámara o el micrófono* | M |
| Aviso antes de un evento, con botón para entrar a la reunión | S |
| Elegir qué apps pueden avisar (boring.notch lo agregó en su 2.8) | S |
| Botones y respuesta en los avisos: hoy solo se abren o se borran | L |
| Letra sincronizada en el notch: Vantel Música ya la tiene | S |
| Espejo de cámara antes de una llamada | M |
| Extensiones de terceros (Atoll tiene un SDK) | L |

### Barra y widgets

Referentes: YASB, Seelen UI.

Ya tiene 39 widgets, islas, pastillas, varios monitores y bandeja propia.

| Falta | Tamaño |
| --- | --- |
| Widget propio: el resultado de un comando o un texto a elección | M |
| Que cambie con una ventana maximizada (anotado en la 2.6) | S |
| Ocultarse sola: el notch y el dock pueden, la barra no | S |
| Widgets en el escritorio (anotado en la 2.6) | L |
| Varias zonas horarias en el reloj | S |

### Dock y ventanas

Referentes: Seelen UI, RustyFiles, PowerToys.

Ya tiene vista previa, archivos recientes, contador de avisos, íconos propios y varios monitores.

| Falta | Tamaño |
| --- | --- |
| **Acomodar ventanas**: zonas o mosaico. Vantel no tiene nada de esto | L |
| Dock a la izquierda o a la derecha (la opción ya se guarda) | M |
| Carpetas que se despliegan y grupos de apps | M |
| Avance de la app sobre su ícono, como la barra de Windows* | M |
| Tareas propias de cada app en el clic derecho (hoy solo archivos recientes) | M |

### Menú Inicio y buscador

Referentes: Raycast, PowerToys Command Palette, Flow Launcher, Everything.

Ya tiene apps, ajustes, archivos, cuentas y unidades.

| Falta | Tamaño |
| --- | --- |
| Índice al día en vez de recorrer los discos cada vez. Archivos ya sabe hacerlo (`explorador/indice.rs`) | M |
| Cambiar a una ventana abierta | S |
| Órdenes: apagar, silenciar, modo oscuro, vaciar papelera. Ya existen como interruptores | S |
| Buscar en el portapapeles, las notas, los pendientes y los correos | M |
| Buscar **dentro** de los archivos | L |
| Elegir el buscador web: hoy es Google fijo (`src/indice.rs:439`) | S |
| Monedas y zonas horarias en las conversiones | S |
| Textos guardados que se escriben con una abreviatura | M |
| Emojis y símbolos | S |
| Extensiones | L |

### Íconos

14 estilos y 88 íconos, con uno propio (Mapple).

| Falta | Tamaño |
| --- | --- |
| Los botones de Archivos, PDF, Notas, Video e Imágenes usan siempre la fuente de Windows y no el estilo elegido. Pasarlos a uno incluido resuelve también el error 3 | M |
| Íconos de archivos y carpetas a elección (hoy hay un solo dibujo) | M |
| Paquetes de íconos para el dock, importables como los temas | M |
| Fuente SVG de los logos de Mail, Música, Video, Imágenes, Descargas, Monitor, Ajustes y Desinstalador: solo hay PNG e ICO | S |

### Temas, fondos y Ajustes

Es de lo más fuerte: 32 temas, temas propios desde cinco colores, contraste comprobado y cambio al
instante en todas las ventanas. No se encontraron fallas de contraste en las imágenes revisadas.

| Falta | Tamaño |
| --- | --- |
| Cambiar de tema a una hora o al atardecer | S |
| Galería para compartir temas (hoy se pasa el archivo a mano) | M |
| Imagen de fondo dentro de Archivos (Files la tiene) | S |
| Fondo distinto por monitor | M |
| Atajos de teclado editables: hoy se elige de una lista corta | M |
| Respaldo automático de la configuración | S |

### Archivos

Referentes: RustyFiles 1.3.4, Files 4.4.2, File Pilot.

Ya tiene pestañas, doble panel, vista previa, etiquetas, comprimidos como carpetas, renombrar en masa,
duplicados, uso del disco, deshacer, papelera y reemplazo del Explorador.

| Falta | Quién lo tiene | Tamaño |
| --- | --- | --- |
| Recuperar las pestañas al abrir | RustyFiles | S |
| Vista de columnas | RustyFiles, Files | M |
| Agrupar por tipo, fecha o tamaño | RustyFiles | M |
| Pausar y reanudar copias, límite de velocidad y verificación | RustyFiles | L |
| FTP y SFTP | RustyFiles; Files (FTP) | L |
| Nubes (Drive, OneDrive, Dropbox) | RustyFiles, Files | L |
| Estado de Git | RustyFiles, Files | M |
| Comparar dos carpetas | RustyFiles | M |
| Modificar un ZIP o 7z sin extraerlo | RustyFiles | M |
| Fijar pestañas y sacarlas a otra ventana | RustyFiles | M |
| Reglas para ordenar carpetas | RustyFiles | L |
| Enviar archivos a otro equipo de la red | RustyFiles (Ferry) | L |
| Barra de herramientas y atajos a elección | Files | M |
| Más columnas: dimensiones, duración, autor | Explorador de Windows* | M |
| Vista previa de video, sonido y PDF de varias páginas (hoy, una imagen) | RustyFiles | M |

### PDF

Referente: SumatraPDF.

Ya tiene edición de texto, firma dibujada, unir, extraer, comprimir y documentos dentro de documentos.
**Es la app con el hueco más grande:** le falta lo básico de leer.

| Falta | Tamaño |
| --- | --- |
| **Seleccionar y copiar texto con el mouse.** Arrastrar mueve la página, y solo se puede copiar la página entera (`src/pdf/mod.rs:1852`) | M |
| **Resaltar, subrayar y comentar** | L |
| **Rellenar formularios** | L |
| Pestañas | M |
| Miniaturas de páginas y reordenarlas arrastrando | M |
| Dos páginas lado a lado y modo libro | M |
| Copiar texto de un PDF escaneado: el OCR ya existe en Recorte | M |
| Poner contraseña | M |
| EPUB, MOBI, CBZ, DjVu y XPS | L |
| Leer en voz alta | M |
| Tapar datos de verdad (censurar) y marca de agua | M |
| Comprobar firmas digitales | L |

### Notas

Referentes: Bloc de notas de Windows 11, Notepad++*.

Ya tiene pestañas, sesión guardada, Markdown con formato, tablas y colores de código.

| Falta | Tamaño |
| --- | --- |
| Corrector ortográfico (el Bloc de notas lo trae; Windows ofrece la función) | M |
| Buscar con expresiones regulares y en todas las pestañas | S |
| Varios cursores | L |
| Imágenes dentro de una nota Markdown | M |
| Exportar a PDF o HTML: Convertir ya sabe hacerlo | S |
| Unir las notas rápidas de la barra con la app: hoy son dos mundos separados | M |

### Convertir y Comprimir

Cubre lo principal. Falta: salida en OGG y Opus (M), leer SVG (S), guardar combinaciones de opciones (S),
unir videos y agregar subtítulos (M), y reparar o probar un comprimido (S).

### Mail

Referente: Thunderbird.

Ya tiene bandeja unificada, IMAP, JMAP, reglas, posponer, envío programado, plantillas y búsqueda.

| Falta | Tamaño |
| --- | --- |
| Invitaciones de calendario: ver, aceptar o rechazar | M |
| Botón para cancelar suscripciones | S |
| Corrector ortográfico al redactar | M |
| Exchange o Microsoft Graph (Thunderbird 145 y 154 los agregaron) | L |
| Contactos sincronizados con la cuenta | L |
| Correo cifrado (PGP y S/MIME) | L |
| Abrir archivos `.eml` e importar de otro programa | M |
| Avisar qué rastreadores se bloquearon (las imágenes ya vienen bloqueadas) | S |

### Calendario, alarmas y pendientes

| Falta | Tamaño |
| --- | --- |
| Aviso antes de un evento: hoy no hay ninguno | S |
| Eventos que se repiten, invitados y enlace de reunión | M |
| Calendario sin cuenta, y otros aparte de Google (CalDAV, Outlook, `.ics`) | L |
| Vista de semana y de día | M |
| Posponer una alarma | S |
| Fecha, repetición, prioridad y listas en los pendientes | M |

### Portapapeles, Estante y Enviar a…

Ya respeta lo que los gestores de contraseñas marcan como privado, y «Enviar a…» es algo que ninguna de las
otras tiene igual. Falta: buscar en el historial (S), conservar el formato original (M; hoy
guarda solo texto plano), pasar de 200 elementos (S) y excluir apps (S).

### Imágenes

Referente: ImageGlass 10.

Ya es rápida y abre HEIC, AVIF, JPEG XL y RAW.

| Falta | Tamaño |
| --- | --- |
| Guardar el giro: hoy se pierde al pasar de foto | S |
| Recortar y cambiar el tamaño | M |
| Presentación | S |
| SVG y PSD | M |
| Imprimir, poner de fondo, renombrar | S |
| Cuentagotas | S |
| Colores exactos según el perfil de la foto y HDR | M |
| Ver dos fotos lado a lado | M |

### Música

Referentes: MusicBee, foobar2000.

| Falta | Tamaño |
| --- | --- |
| Ecualizador | M |
| Volumen parejo entre canciones (ReplayGain) | M |
| Editar título, artista y carátula | M |
| Elegir varias canciones a la vez | S |
| Importar y exportar listas M3U | S |
| Podcasts | L |
| Last.fm | S |
| Apagado automático | S |
| Reproductor chico | S |

### Video

Referentes: IINA, VLC.

| Falta | Tamaño |
| --- | --- |
| Capítulos | M |
| Miniatura al pasar por la barra de avance | M |
| Buscar subtítulos en internet | M |
| Subtítulos con imagen (PGS, VobSub) y estilos de ASS: hoy queda solo el texto | L |
| Repetir un tramo (A-B) | S |
| Ajustar brillo, contraste y sonido | M |
| Formatos que Windows no trae: depende de Media Foundation, mientras IINA usa mpv | L |

### Descargas

Referente: AB Download Manager.

| Falta | Tamaño |
| --- | --- |
| **Extensión para el navegador.** Hoy hay que copiar el enlace a mano | L |
| Avisar cuando termina, y seguir con la ventana cerrada | M |
| Programar horario | S |
| Unir video y sonido separados (pendiente desde la 2.0) | M |
| Comprobar el SHA-256 | S |
| Usuario y contraseña, proxy, FTP | M |
| Seguir compartiendo torrents si se quiere | S |

### Capturas y grabación

Referente: ShareX.

| Falta | Tamaño |
| --- | --- |
| **Difuminar o tapar datos** | S |
| **Escribir texto** y poner números sobre la captura | S |
| Más de cuatro colores y elegir el grosor | S |
| Captura larga con desplazamiento | L |
| Captura con cuenta atrás | S |
| Grabar en GIF, pausar, 60 cuadros por segundo (hoy, 30 fijos) y mostrar los clics | M |
| Cuentagotas de pantalla | S |

### Monitor

Falta: programas que parten con Windows (M), servicios (M), uso de gráfica y red por proceso (M), ventiladores
(S) y ver qué programa tiene tomado un archivo (M). **Los programas de inicio no están en ninguna app de
Vantel.**

### Actualizador

Referente: UniGetUI. Falta: buscar e instalar programas nuevos (M), guardar la lista para otro equipo (S),
Microsoft Store y npm (M), ver las novedades antes de actualizar (S) y volver a una versión anterior (M).

### Desinstalador, Espacio y Propiedades

Falta: punto de restauración antes de desinstalar (S), programas de inicio (M), lectura directa del índice
del disco para analizar más rápido, como WizTree* (L), exportar el análisis (S), y permisos y versiones
anteriores en Propiedades (hoy abre la hoja de Windows) (M).

### Instalador, idiomas y soporte

| Falta | Tamaño |
| --- | --- |
| Publicar en winget y Scoop: no hay manifiestos en el repositorio | S |
| Versión portátil | M |
| Versión nativa para ARM64: hoy corre emulada | M |
| Más idiomas: tiene 8, RustyFiles dice 49. Italiano, coreano, polaco y turco serían los siguientes | M |
| Que la comunidad pueda traducir: las frases viven dentro de un archivo Rust de 24.800 líneas | M |

## 3. En qué Vantel ya va adelante

- Una sola instalación de 28 MB con correo, PDF, música, video, descargas y escritorio.
- «Enviar a…» entre todas las apps.
- Un mismo tema para todo, con contraste comprobado por pruebas.
- Sin telemetría ni cuentas, y con historial de cambios y política de privacidad detallados.

La competencia más directa ya no es Files, es RustyFiles: también suma dock, menú Inicio, isla, portapapeles,
descargas, capturas y monitor. Vantel le gana en correo, PDF, música y temas; pierde en Archivos.

## 4. Orden propuesto

1. **2.9.2, arreglos:** errores 1, 2, 5, 6, 8, 9, 12, 13 y 17. Son chicos y evitan pérdida de datos.
2. **2.10, leer y capturar:** en PDF, seleccionar texto, miniaturas y pestañas; en Recorte, texto, números y
   difuminar; en Imágenes, guardar el giro y recortar.
3. **2.11, buscador y notch:** órdenes, ventanas e índice al día; avance en vivo, aviso de eventos y apps que
   pueden avisar.
4. **2.12, Archivos:** recuperar pestañas, columnas, agrupar, y pausar copias.
5. **3.0, lo grande:** acomodar ventanas, resaltar y formularios en PDF, extensión del navegador, FTP y SFTP,
   lector de pantalla.

No conviene por ahora: extensiones de terceros, mosaico automático al estilo Linux, correo cifrado y un motor
de video propio. Cuestan mucho y las usa poca gente.

## 5. Fuentes

- [SumatraPDF, historial de versiones](https://www.sumatrapdfreader.org/docs/Version-history) (mezcla la 3.6 con la 3.7 preliminar) y [formatos](https://www.sumatrapdfreader.org/free-pdf-reader)
- [RustyFiles](https://github.com/gelenmedya/rustyfiles)
- [Files](https://files.community/) y [su documentación](https://files.community/docs/)
- [File Pilot](https://filepilot.tech/)
- [Atoll](https://github.com/Ebullioscopic/Atoll) y [boring.notch](https://github.com/TheBoredTeam/boring.notch) (parte de su lista es plan, no función terminada), con [sus cambios](https://mac.softpedia.com/progChangelog/Boring-Notch-Changelog-143461.html)
- [Seelen UI](https://github.com/eythaann/seelen-ui) y [YASB](https://sourceforge.net/projects/yasb/)
- [Alternativas a la búsqueda de Windows](https://www.windowscentral.com/microsoft/windows-11/6-alternatives-to-replace-the-search-functionality-on-windows-11)
- Thunderbird: [Exchange](https://heise.de/-11080734) y [Graph](https://www.linuxjournal.com/index.php/content/thunderbird-154-released-system-tray-mode-microsoft-graph-support-and-major-mail-fixes)
- [ImageGlass 10](https://imageglass.org/news/introducing-imageglass-10-rebuilt-for-speed-and-cross-platform-support-107)
- [MusicBee](https://www.getmusicbee.com) y [foobar2000](https://foobar2000.org/)
- [IINA y VLC](https://alternativeto.net/software/iina/vs/vlc-media-player/)
- [AB Download Manager](https://www.techspot.com/downloads/7887-ab-download-manager.html)
- [ShareX y Recortes de Windows](https://getsharex.com/compare/sharex-vs-snipping-tool/)
- [UniGetUI](https://devolutions.net/unigetui/release-notes/)
- [Bloc de notas de Windows 11](https://www.thurrott.com/books/windows-11-field-guide/productivity-apps/334641/notepad-25h2)

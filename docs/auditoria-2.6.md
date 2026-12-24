# Auditoría y dirección de producto (2.6)

Hecha el 2026-12-23 sobre la 2.5.12 (rama `version-2.1.0`, sin cambios pendientes). Qué había, qué se
decidió y por qué. Lo que se resolvió en la 2.6 lleva ✔; lo demás queda anotado con su prioridad.

## 1. Cómo está hecho Vantel

Un solo programa en Rust (137.000 líneas; 23.500 son traducciones) que corre como varios procesos:

| Proceso | Qué es |
| --- | --- |
| Guardián (`guardian.rs`) | vuelve a abrir la barra si se cae |
| Barra (`main.rs`) | barra, notch, dock, menú Inicio, buscador, fondos y avisos, en un hilo de interfaz con Direct2D |
| Una por app | Archivos, Notas, PDF, Video e Imágenes con Direct2D; el resto con egui |

- Cada app es un enlace duro a `vantel.exe` con otro nombre: no ocupa espacio y Windows la muestra aparte.
- Se comunican por `config.toml`, mensajes de ventana y mutex. No hay servicios ni puertos abiertos.
- El color sale de `tema.rs` y las medidas de `diseno.rs`.

## 2. Hallazgos

| # | Prioridad | Problema | Evidencia | Estado |
| --- | --- | --- | --- | --- |
| 1 | Alta | Cambiar el tema no llegaba a las apps abiertas | solo `main.rs` miraba `config.toml` | ✔ `aspecto.rs` |
| 2 | Alta | No se podía elegir qué instalar ni quitar una app | sin `[Components]`; `APPS` fijo en el código | ✔ `modulos.rs` |
| 3 | Alta | La configuración se podía perder | `fs::write` directo; un archivo a medias se leía como el de fábrica y se guardaba encima | ✔ escritura atómica y copia del dañado |
| 4 | Alta | El historial del portapapeles no se podía apagar | `WM_CLIPBOARDUPDATE` siempre leía y guardaba | ✔ interruptor |
| 5 | Media | El buscador ofrecía «Vantel Connect», que no abría nada | `indice.rs` usaba `vantel:connect` | ✔ |
| 6 | Media | «Volver a lo de fábrica» no volvía a la de fábrica | usaba `Config::default()` y no `fabrica()` | ✔ |
| 7 | Media | Ajustes repartía 29 páginas en tres menús | pestañas arriba, lista y páginas sueltas abajo | ✔ un solo menú |
| 8 | Media | Todas las miniaturas de tema llevaban la hoja de Mapple | `vista_previa` la dibujaba en cualquier tema refinado | ✔ |
| 9 | Media | Primera vez de 14 pantallas, sin elegir nada | `recorrido.rs` | ✔ asistente de 5 pasos |
| 10 | Baja | Textos cortados en el notch y la bienvenida | «Portapapeles (histori»; el ícono de Imágenes no salía | ✔ |
| 11 | Media | `cargo clippy` termina con 12 errores y unas 250 advertencias | sale así antes de la 2.6 | ✔ los errores (2.7.1); quedan las advertencias |
| 12 | Media | Archivos muy grandes: `main.rs`, `ajustes.rs`, `desplegables.rs` (más de 4.000 líneas cada uno) | las páginas nuevas ya van en archivos aparte | pendiente, por partes |
| 13 | Media | El token de Google Calendar se guarda sin cifrar | la política de privacidad lo dice | pendiente: DPAPI |
| 14 | Media | El instalador no tiene firma Authenticode | solicitud a SignPath en curso | pendiente |
| 15 | Baja | En una ventana muy angosta, los botones de Archivos se enciman | «Ordenar» sobre «Nuevo» a unos 800 px con escala 130 % | pendiente |
| 16 | Baja | Tres ganchos globales (un teclado, dos de mouse) | cada uno se pone solo si su función está activa, salvo el de teclado | aceptado |

Lo que está bien y se conserva: actualizaciones con Ed25519 y SHA-256 comprobados antes de tocar el disco,
`pdfium.dll` cargado por ruta completa, sin telemetría, y dibujo solo cuando algo cambia.

## 3. Referentes: qué se tomó y qué no

| Referente | Lo que hace bien | En Vantel |
| --- | --- | --- |
| [PowerToys](https://devblogs.microsoft.com/commandline/powertoys-0-93-is-here-faster-command-palette-new-dashboard-ux-and-more/) | cada módulo con su interruptor en un solo panel | Administrar aplicaciones, separando *desactivar* de *desinstalar* |
| [Raycast](https://www.raycast.com/changelog/windows/0-55) | estudio de temas que se comparten; pares claro y oscuro | temas propios en archivo, sin cuenta ni pago |
| [Linear](https://linear.app/now/how-we-redesigned-the-linear-ui) | un tema sale de tres valores en vez de 98 | un tema sale de cinco colores y el contraste se corrige solo |
| [Dynamic Island](https://developer.apple.com/design/human-interface-guidelines/live-activities.md) | un estado distinto para cada tamaño | reposo, momentáneo y abierto con forma y color propios |
| [Fluent](https://learn.microsoft.com/en-us/windows/apps/design/signature-experiences/materials) | desenfoque solo en lo que flota | vidrio en barra y paneles; ventanas lisas |
| [TranslucentTB y Windhawk](https://windhawk.net/mods/dynamic-taskbar-transparency) | la barra cambia según haya ventanas maximizadas | idea anotada, no hecha |
| [NanaZip](https://helpdeskgeek.com/nanazip-review-windows-11/) | integración en el menú de Windows | ya existía en Vantel Archivos |

Segunda ronda, para el rediseño de la 2.7:

| Referente | Lo que hace bien | En Vantel |
| --- | --- | --- |
| [RustyFiles](https://github.com/gelenmedya/rustyfiles) (MIT) | marco, menú lateral y hoja en todas sus apps; monitor con celdas de calor | el armazón común y las celdas de ámbar a rojo del Monitor |
| [Files](https://github.com/files-community/Files) (MIT) | contenido en una hoja sobre un marco teñido; marca del acento a la izquierda | la hoja, el tinte del marco y la marca de Vantel Dark, Light y Fluent |
| [Arc](https://en.wikipedia.org/wiki/Arc_(web_browser)) | un color por espacio y la barra lateral como ancla | el marco toma un tinte del acento; el menú lateral está en todas las apps |
| [Start11](https://www.stardock.com/blog/523496/introducing-start11-v2) | la barra puede flotar y separarse del borde | ya existía en la barra; idea de varios estilos de Inicio, anotada |
| RoundedTB (GPL) | márgenes, radio y segmentos de la barra | solo como referencia: no se usó su código |
| Ditto (GPL) | historial del portapapeles local, con teclado | ya existía así; no se usó su código |
| EarTrumpet | volumen por app con su nivel en vivo | idea anotada, no hecha |

De Notion no hay documentación oficial de su diseño: no se le atribuye nada.

**Dirección.** Vantel no imita a otro sistema: es un escritorio hecho de piezas que la persona elige, con un
solo material (tarjeta, borde de un pelo, un acento por vista) y todo dentro del PC.

## 4. Decisiones de arquitectura

### Módulos: un programa, no quince

Separar las apps en programas distintos repetiría en cada uno egui, fuentes, íconos y traducciones. Hoy la
suite pesa unos 28 MB. Por eso «instalar» una app no copia otro programa:

| | Núcleo | App | Función |
| --- | --- | --- | --- |
| Ejemplos | barra, Ajustes, widgets | PDF, Notas, Mail | dock, notch, buscador |
| Instalar | siempre | crea su exe, «Abrir con» y lugar en Inicio; PDF suma `pdfium.dll` (8 MB) | no aplica |
| Desactivar | no | sigue instalada, no aparece | se apaga |
| Desinstalar | con Vantel | borra lo anterior y conserva los datos | no aplica |

- `config.toml` guarda solo lo que **falta** (`[modulos] quitados`, `apagados`): una configuración vieja o una
  app nueva parten con todo.
- `modulos::sincronizar` deja a Windows igual a la configuración. Se puede repetir sin efectos.
- El instalador deja `modulos-instalador` junto al exe y la app lo aplica una vez. Al revés, la app deja
  `modulos-actuales` para que el instalador parta marcado como está todo hoy.
- Una actualización silenciosa nunca cambia lo elegido.
- El motor de PDF se recupera del mismo `Vantel-Setup.exe` de esa versión, con `/SOLOMOTOR`, pasando por la
  misma comprobación de firma. No hay un paquete aparte que publicar, firmar ni versionar.
- No hay actualización por componente: comparten programa y se actualizan juntos.

**Para publicar:** instalar PDF después necesita que exista la release `vX.Y.Z` de esa misma versión en GitHub.

### Temas

- `temas_propios.rs` arma un tema desde cinco colores. `tema::por_id` sigue siendo la única puerta: barra,
  dock, notch y apps no cambiaron.
- `aspecto.rs` guarda lo que va por encima del tema y avisa a cada proceso. Un hilo por proceso espera a
  Windows (cambios en la carpeta y en el modo claro u oscuro) sin consultar cada tanto.
- Un `.vanteltema` solo trae colores y números. Se limita su tamaño, se valida y su nombre no puede salir
  de la carpeta de temas.

## 5. Lo que sigue

1. Widgets en el escritorio (hoy viven en la barra y en el notch).
2. Densidad y tamaño de interfaz en la barra y el dock (hoy tienen sus propios controles).
3. Barra que cambia con una ventana maximizada.
4. Limpiar `clippy` y partir los archivos grandes.

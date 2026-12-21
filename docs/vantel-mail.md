# Vantel Mail: arquitectura

Cliente de correo integrado en Vantel. Todo el código está en Rust, en `src/mail`, y la interfaz usa egui como el resto de la suite. No hay navegador, WebView ni servidores de Vantel: cada cuenta se conecta directo con su proveedor.

Se abre con `vantel.exe --mail` (o `VantelMail.exe`). La tarea programada usa `--mail-fondo`, que trabaja sin ventana y termina.

## Módulos

| Archivo | Qué hace |
|---|---|
| `modelo` | Cuentas, carpetas, mensajes, borradores, contactos, preferencias y fechas |
| `red`, `imap`, `smtp`, `jmap` | Protocolos. TLS con rustls; sin cifrar solo hacia este mismo equipo |
| `oauth` | OAuth 2.0 con PKCE (Microsoft y Google) y DPAPI |
| `proveedores` | Servidores de cada dirección: tabla propia, registro MX, autoconfig y lista pública de Thunderbird |
| `almacen`, `extras` | Base SQLite, índice de búsqueda, cola de cambios, salida, contactos, reglas |
| `motor`, `salida` | Cola de trabajo, sincronización, envíos y borradores en el servidor |
| `busqueda`, `filtros` | Operadores de búsqueda y reglas locales |
| `retencion`, `recomendacion`, `panel` | Límites de espacio y limpieza de copias locales |
| `html`, `pintar_html`, `fotos` | Lectura del HTML, su dibujo con egui y sus imágenes |
| `rico`, `editor`, `mime`, `redactor` | Texto con formato, armado de correos y redacción |
| `avisos` | Notificaciones y Programador de tareas |
| `mod`, `lista`, `lector`, `contactos`, `cuentas`, `opciones`, `impresion` | Interfaz |

Para sumar un proveedor con IMAP basta una línea en `proveedores::PROVEEDORES`. Para otro protocolo, una variante de `Protocolo` y sus ramas en `motor` y `salida`.

## Dependencias propias de Mail

`rusqlite` (SQLite con FTS5), `rustls` y `webpki-roots`, `mail-parser` y `mail-builder`, y `scraper` (html5ever y selectores CSS). JMAP, OAuth y autoconfig usan `ureq`, que Vantel ya traía. SQLite es la única pieza en C.

## Inicio de sesión

- **Contraseña o contraseña de aplicación:** Gmail, Yahoo, iCloud, Fastmail, dominios propios.
- **OAuth:** se abre el navegador, la respuesta vuelve a un puerto local al azar y se comprueba el `state`. Los tokens se renuevan solos.
- **Guardado:** contraseñas y tokens se cifran con DPAPI. Solo los puede leer la misma persona en el mismo equipo. Nunca se escriben en el registro.

| Proveedor | Requisito |
|---|---|
| Outlook, Hotmail, Microsoft 365 | Registro en Microsoft Entra (`VANTEL_MICROSOFT_ID`) o un id propio |
| Gmail con inicio de sesión de Google | Cliente propio (`VANTEL_GMAIL_ID`, `VANTEL_GMAIL_SECRETO`) y verificación de Google por el permiso restringido |
| Gmail con contraseña de aplicación | Verificación en dos pasos activada |

## Base de datos

`%APPDATA%\Vantel\mail\mail.db`, versión 2. La primera vez se copian los datos de Vantel Connect; los originales no se tocan.

- `cuentas`, `espacios`, `carpetas`, `mensajes`, `adjuntos`, `etiquetas`, `mensaje_etiqueta`
- `referencias`: Message-ID → conversación
- `operaciones`: cambios hechos aquí que el servidor todavía no conoce
- `borradores`: también la salida (estado, hora e intentos). El correo armado queda en `salida/<id>.eml`
- `contactos`, `plantillas`, `firmas`, `filtros`, `seguimientos`, `confiables`, `ajustes`
- `fts`: índice FTS5 sin copia del contenido, al día con disparadores

## Sincronización

1. Se mandan los cambios en cola. Los iguales van juntos.
2. Se abre cada carpeta. Si su huella (UIDVALIDITY, HIGHESTMODSEQ, UIDNEXT y total) no cambió, no se pide nada más.
3. Se piden los mensajes nuevos por UID, y se comparan marcas y borrados de los 300 más recientes.
4. Si cambia UIDVALIDITY, la carpeta se vuelve a leer.

En JMAP se usa `Email/changes` desde el último estado. Con la ventana abierta, IMAP IDLE avisa al instante.

**Conflictos:** lo que cambió la persona y sigue en cola manda sobre lo que dice el servidor. Si el servidor rechaza un cambio tres veces, se deshace aquí y se avisa.

**Errores:** cada cuenta tiene su propio estado. Los fallos de red esperan el doble cada vez, hasta 30 minutos. Los de contraseña esperan 30 minutos, para no bloquear la cuenta.

**Hilos del sistema:** seis para todas las cuentas, más uno dormido por cuenta con IDLE. Cada cuenta tiene dos carriles con su propia conexión: las revisiones de fondo y lo que pide la persona. Así, enviar o abrir un correo no espera a una descarga. No se usa Tokio porque casi todo el tiempo se espera a SQLite o a un solo servidor por cuenta.

## Envíos

1. Al enviar, el correo queda armado en un archivo con su Message-ID fijo.
2. Quien lo va a mandar lo reserva con una sola orden de SQLite: la ventana y la tarea de Windows no pueden tomarlo a la vez.
3. Solo se reintenta si es seguro que no salió.
4. Si la conexión se corta después de entregarlo, queda «en duda». En Gmail y Outlook se busca en Enviados. En los demás decide la persona. Nunca se reenvía solo.

Los programados salen con Mail cerrado si el equipo está encendido, con la sesión iniciada y con internet. Si estaba apagado, salen al volver.

## Seguridad

- Scripts, formularios, marcos, objetos y hojas de estilo externas no se interpretan.
- Las imágenes de internet están bloqueadas por defecto. Al pedirlas, se rechazan las direcciones locales y privadas, también en las redirecciones.
- Los enlaces cuyo texto es la dirección de otro sitio se confirman antes de abrir.
- Los adjuntos que pueden ejecutar programas no se abren desde Mail. Todo lo guardado lleva la marca de internet de Windows.
- Limpiar el almacenamiento solo quita copias locales. Eliminar del servidor siempre se confirma.

## Limitaciones

- El HTML se dibuja con un motor propio: tablas, colores, imágenes, listas y botones se ven bien; diseños con `position`, flexbox, fondos con imagen o `rowspan` se simplifican.
- Las reglas son de este equipo. Las del proveedor no se leen ni se cambian.
- Pospuestos, fijados y pendientes son solo de este equipo.
- Las etiquetas se guardan en el servidor en Gmail, JMAP y los IMAP que aceptan palabras clave.
- El envío programado depende de este equipo: no hay un servidor que lo haga por él.
- No hay POP3 ni Exchange (EWS).

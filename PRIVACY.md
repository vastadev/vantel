# Privacy policy

[Español](#política-de-privacidad)

Vantel has no accounts and no telemetry. Your files, notes, clipboard history and settings stay on your PC.

Some features connect to the internet. As with any connection, the service receives your IP address.

| Feature | Service | When | What else is sent |
|---|---|---|---|
| New versions | GitHub | When Vantel starts, every 4 hours, and when you check from Settings. With automatic updates off it still checks, but downloads nothing until you ask | Nothing |
| Approximate location | GeoJS (geojs.io) | While the weather is shown and automatic location is on | Nothing |
| Weather | Open-Meteo | While the weather is shown | Approximate coordinates, or the name of the city you search for |
| Lyrics | LRCLIB | When you ask for lyrics, or on every song if you turn that on in Music or in the notch | Title, artist and length |
| Song name | YouTube | When you ask for lyrics for a file that came from YouTube and has no artist | The video ID |
| Radio and free music | Radio Browser, Audius, and the station or song you play | When you search or play | Your search and, for radio, your country |
| Podcasts | Apple's public podcast directory, and the site of each show you follow | When you search, open or play a show | Your search |
| Exchange rates | ExchangeRate-API (open.er-api.com) | When you type a currency in search, at most every 12 hours | Nothing: not the amount nor the currencies |
| Google Calendar | Google | Only if you connect your account | Sign-in and your calendar requests |
| Vantel Mail | Your email provider | Only if you add an account | Sign-in, and the messages and changes you make |
| Unsubscribe | The site named in the email | Only when you click it and confirm | The request to take you off that list |
| Downloads | The sites you choose | When you download | The download request |
| Torrents | Trackers, the DHT network and other peers | When you download a torrent | The torrent ID. Other peers can see your IP address |
| Program updates | winget, Scoop, Chocolatey or pip | When you open the updater, or regularly if you add its widget | Whatever each manager sends |
| Web search | The search engine you choose, in your browser | When you choose to search the web | Your search |

Each service applies its own privacy policy.

**On your PC only:** Vantel Cleaner measures and deletes locally and sends nothing. Search inside files asks the index Windows already has. The camera mirror in the notch shows the picture and does not record it. The browser extension hands the link you download (and the cookies that site needs, only if you grant that permission) to Vantel on the same PC, not to any server.

## Google Calendar data

This applies only if you connect your Google account. The connection goes directly from your PC to Google. Vantel has no servers that receive this data.

- **What Vantel accesses:** your account's email address and basic identifier, and the events in your primary calendar (title, dates and times, location, description, and whether you can edit them). Google's response can include other event details, such as guests, which Vantel does not show or store.
- **What it is used for:** showing your events in the calendar and the notch, creating, editing or deleting events when you ask, and showing which account is connected. Nothing else. Vantel does not create aggregated or anonymized data from it.
- **Who it is shared with:** nobody. It is not sold, used for advertising, or used to train AI models. The changes you make are sent only to Google.
- **How it is protected:** all communication with Google is encrypted (HTTPS). Your password is entered on Google's page and Vantel never sees it. The sign-in tokens and your email address are saved in `%APPDATA%\Vantel\google.json`, encrypted with your Windows session (DPAPI). Copied to another PC or another Windows user, that file cannot be read. A program running under your own Windows account could still read it.
- **How long it is kept:** events are held only in memory, and are gone when you close Vantel or disconnect. The sign-in file stays until you disconnect or the session stops being valid. Uninstalling Vantel does not delete it.
- **How to delete it:** use **Disconnect Google** in Settings, which deletes the sign-in file. To also revoke the permission, go to [your Google Account connections](https://myaccount.google.com/connections). Events you created stay in your Google Calendar until you delete them.

Vantel's use and transfer of information received from Google APIs adheres to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements.

## Vantel Mail data

This applies only if you add an email account. Your PC connects directly to your email provider. Vantel has no servers that receive your messages, passwords or contacts.

- **What is saved on your PC:** your accounts, copies of your messages and attachments, drafts, scheduled emails, contacts, signatures, templates and rules, in `%APPDATA%\Vantel\mail`.
- **How it is protected:** passwords and sign-in tokens are encrypted with your Windows session. Passwords are never sent to a mail server over an unencrypted connection. The messages, attachments and contacts saved on your PC are not encrypted by Vantel, so anyone with access to your Windows account could read them.
- **Server lookup:** for domains Vantel does not recognize, it checks the domain's DNS records, the domain itself and, if needed, Thunderbird's public list (autoconfig.thunderbird.net). Only the domain is sent, not your full address.
- **Images in messages:** images from the internet are blocked by default. If you allow them, the sites that host them receive your IP address and may learn that you opened the message.
- **Scheduled emails:** they are sent from your PC by a Windows task, even if Mail is closed.
- **Who it is shared with:** only your provider and the people you write to. It is not sold, used for advertising, or used to train AI models.
- **How to delete it:** removing an account in Mail deletes its password and the copies of its messages from your PC. Your contacts and drafts stay. Your messages stay with your provider. Uninstalling Vantel does not delete this data; to remove all of it, close Vantel and delete the `%APPDATA%\Vantel\mail` folder.

## How to turn it off

- **Location:** clear the option in the installer, or turn off **Automatic location** under Weather in Settings. You can choose a city instead.
- **Weather:** turn off both the weather widget and the notch, or turn off automatic location without choosing a city.
- **The other features** connect only when you use them or turn them on, except for the check for new versions.

Contact: hola@capataz.cl

---

# Política de privacidad

Vantel no tiene cuentas ni telemetría. Tus archivos, notas, historial del portapapeles y ajustes se quedan en tu PC.

Algunas funciones se conectan a internet. Como en cualquier conexión, el servicio recibe tu dirección IP.

| Función | Servicio | Cuándo | Qué más se envía |
|---|---|---|---|
| Versiones nuevas | GitHub | Al abrir Vantel, cada 4 horas y cuando lo revisas en Ajustes. Sin actualizaciones automáticas también revisa, pero no descarga nada hasta que lo pidas | Nada |
| Ubicación aproximada | GeoJS (geojs.io) | Mientras se muestra el clima y la ubicación automática está activa | Nada |
| Clima | Open-Meteo | Mientras se muestra el clima | Coordenadas aproximadas, o el nombre de la ciudad que buscas |
| Letras | LRCLIB | Cuando pides la letra, o en cada canción si lo activas en Música o en el notch | Título, artista y duración |
| Nombre de una canción | YouTube | Al pedir la letra de un archivo que viene de YouTube y no dice el artista | El identificador del video |
| Radio y música libre | Radio Browser, Audius y la radio o canción que pongas | Cuando buscas o reproduces | Lo que buscas y, en la radio, tu país |
| Podcasts | El directorio público de podcasts de Apple y el sitio de cada programa que sigues | Cuando buscas, abres o escuchas un programa | Lo que buscas |
| Cambio de monedas | ExchangeRate-API (open.er-api.com) | Cuando escribes una moneda en el buscador, como máximo cada 12 horas | Nada: ni el monto ni las monedas |
| Google Calendar | Google | Solo si conectas tu cuenta | El inicio de sesión y las consultas a tu calendario |
| Vantel Mail | Tu proveedor de correo | Solo si agregas una cuenta | El inicio de sesión, los mensajes y los cambios que haces |
| Cancelar una suscripción | El sitio que indica el correo | Solo cuando lo pides y lo confirmas | El pedido de sacarte de esa lista |
| Descargas | Los sitios que elijas | Cuando descargas | La solicitud de descarga |
| Torrents | Trackers, la red DHT y otras personas | Cuando descargas un torrent | El identificador del torrent. Otras personas pueden ver tu IP |
| Actualizar programas | winget, Scoop, Chocolatey o pip | Al abrir el actualizador, o cada cierto tiempo si agregas su widget | Lo que envíe cada gestor |
| Buscar en la web | El buscador que elijas, en tu navegador | Cuando eliges buscar en la web | Lo que buscas |

Cada servicio aplica su propia política de privacidad.

**Solo en tu PC:** Vantel Cleaner mide y borra en tu equipo y no manda nada. Buscar dentro de los archivos le pregunta al índice que Windows ya tiene. El espejo del notch muestra la cámara y no la graba. La extensión del navegador le pasa a Vantel, en el mismo PC, el enlace que bajas (y las cookies que ese sitio necesita, solo si le das ese permiso); no usa ningún servidor.

## Datos de Google Calendar

Esto se aplica solo si conectas tu cuenta de Google. La conexión va directo de tu PC a Google. Vantel no tiene servidores que reciban estos datos.

- **A qué accede Vantel:** al correo y al identificador básico de tu cuenta, y a los eventos de tu calendario principal (título, fechas y horas, lugar, descripción y si puedes editarlos). La respuesta de Google puede incluir otros detalles, como los invitados, que Vantel no muestra ni guarda.
- **Para qué los usa:** para mostrar tus eventos en el calendario y el notch, crear, editar o borrar eventos cuando lo pides, y mostrar qué cuenta está conectada. Nada más. Vantel no crea datos agregados ni anonimizados a partir de ellos.
- **Con quién se comparten:** con nadie. No se venden, no se usan para publicidad ni para entrenar modelos de IA. Los cambios que haces se envían solo a Google.
- **Cómo se protegen:** toda la comunicación con Google va cifrada (HTTPS). La contraseña la escribes en la página de Google y Vantel nunca la ve. Los datos de acceso y tu correo se guardan en `%APPDATA%\Vantel\google.json`, cifrados con tu sesión de Windows (DPAPI). Copiado a otro PC o a otro usuario de Windows, ese archivo no se puede leer. Un programa que corra con tu propia cuenta de Windows sí podría leerlo.
- **Cuánto se guardan:** los eventos están solo en memoria y desaparecen al cerrar Vantel o desconectar la cuenta. El archivo de acceso queda hasta que desconectes la cuenta o la sesión deje de ser válida. Desinstalar Vantel no lo borra.
- **Cómo borrarlos:** usa **Desconectar Google** en Ajustes, que borra el archivo de acceso. Para revocar también el permiso, entra a [las conexiones de tu cuenta de Google](https://myaccount.google.com/connections). Los eventos que creaste siguen en tu Google Calendar hasta que los borres.

El uso y la transferencia que hace Vantel de la información recibida de las API de Google cumplen la [Política de Datos del Usuario de los Servicios de las API de Google](https://developers.google.com/terms/api-services-user-data-policy), incluidos los requisitos de uso limitado.

## Datos de Vantel Mail

Esto se aplica solo si agregas una cuenta de correo. Tu PC se conecta directo con tu proveedor de correo. Vantel no tiene servidores que reciban tus mensajes, contraseñas ni contactos.

- **Qué se guarda en tu PC:** tus cuentas, copias de tus mensajes y adjuntos, borradores, envíos programados, contactos, firmas, plantillas y reglas, en `%APPDATA%\Vantel\mail`.
- **Cómo se protege:** las contraseñas y los datos de acceso se cifran con tu sesión de Windows. Las contraseñas nunca se envían a un servidor de correo por una conexión sin cifrar. Vantel no cifra los mensajes, adjuntos ni contactos guardados en tu PC, así que alguien con acceso a tu cuenta de Windows podría leerlos.
- **Búsqueda de servidores:** si Vantel no reconoce tu dominio, consulta sus registros DNS, el propio dominio y, si hace falta, la lista pública de Thunderbird (autoconfig.thunderbird.net). Solo se envía el dominio, no tu dirección completa.
- **Imágenes de los correos:** las imágenes de internet vienen bloqueadas. Si las permites, los sitios donde están reciben tu dirección IP y pueden saber que abriste el mensaje.
- **Envíos programados:** salen desde tu PC con una tarea de Windows, aunque Mail esté cerrado.
- **Con quién se comparten:** solo con tu proveedor y las personas a las que escribes. No se venden, no se usan para publicidad ni para entrenar modelos de IA.
- **Cómo borrarlos:** al quitar una cuenta en Mail se borran de tu PC su contraseña y las copias de sus mensajes. Tus contactos y borradores se conservan. Tus mensajes siguen en tu proveedor. Desinstalar Vantel no borra estos datos; para eliminarlos todos, cierra Vantel y borra la carpeta `%APPDATA%\Vantel\mail`.

## Cómo desactivarlo

- **Ubicación:** desmarca la opción en el instalador, o apaga **Ubicación automática** en Clima, dentro de Ajustes. En su lugar puedes elegir una ciudad.
- **Clima:** apaga el widget del clima y el notch, o apaga la ubicación automática sin elegir ciudad.
- **Las demás funciones** se conectan solo cuando las usas o las activas, salvo la búsqueda de versiones nuevas.

Contacto: hola@capataz.cl

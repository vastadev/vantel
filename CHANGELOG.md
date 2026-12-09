# Cambios

## 1.0.13 (en desarrollo) - 2026-12-09 - Actualizador, calendario editable y arranque rápido

### Actualizador de programas (nuevo)
- Nuevo widget "Actualizar programas": revisa si tus programas tienen versión nueva con winget, Scoop y Chocolatey (las fuentes que no estén instaladas se saltan solas).
- Se activa y desactiva desde Configurar > Actualizador. Apagado no revisa nada ni consume.
- Se elige cada cuánto revisar (1 h a 1 semana, o solo cuando lo pidas), si avisar en la barra y si actualizar solo.
- En el panel se marca qué actualizar, se ve el avance de cada programa (en cola, instalando, listo, error con su motivo) y se puede ignorar un programa. Los ignorados se pueden volver a ofrecer desde Configurar.
- Chocolatey pide permiso de administrador solo para el paquete que actualiza, nunca para Vantel entero. Cada actualización tiene un tiempo máximo y no deja la barra esperando.

### Configurar con pestañas
- Arriba de la ventana hay una fila de pestañas: General, Barra superior, Escritorio, Dock, Actualizador y Otros. A la izquierda solo se ven las páginas de la pestaña elegida.

### Calendario del reloj
- Ahora se pueden abrir y editar los eventos existentes: nombre, fecha, todo el día, hora de inicio y de término, lugar y descripción. Los cambios se guardan en Google Calendar.
- Los eventos de calendarios u organizadores donde no puedes escribir se muestran como "Solo lectura", con un aviso claro y sin botones de guardar o borrar (no se intenta guardar para después fallar).
- Mensajes claros cuando no hay internet, cuando la sesión de Google venció o fue revocada (pide volver a conectar) y cuando el evento ya no existe porque lo borraron en otra parte.
- Si el evento cambió en otra parte mientras lo editabas, Google lo rechaza en vez de pisarlo y Vantel carga la versión nueva.
- Las llamadas a Google tienen tiempo máximo: sin red, nada queda esperando para siempre, y lo que escribiste queda en el editor para reintentar.
- Panel del reloj rediseñado: más ancho, letras y días más grandes, eventos en tarjetas con hora de inicio y término, y lugar.

### Paneles más grandes y visibles
- Nueva opción "Tamaño de los desplegables" (Configurar > Barra superior > Tamaño y forma). De fábrica los paneles de todos los widgets se ven un 15 % más grandes.
- Rediseño de todos los paneles, coherente con cada tema (Vantel es el de referencia):
  - Letra un paso más grande en todos los niveles (los textos chicos ya no bajan de 11,75 pt).
  - Encabezado con ícono y título más grandes.
  - La cifra principal de Procesador, Tarjeta gráfica y Memoria es más grande y, en porcentajes, toma el color de su estado (bien, aviso, alto) o el acento del tema, según el modo de color de los íconos.
  - Barras de progreso un tercio más gruesas.

### Arranque más rápido
- La barra queda lista en unos 0,4 s en vez de 1,5 s:
  - El hilo principal ya no vuelve a leer el procesador, la gráfica y la memoria al arrancar (eso lo hace el hilo de fondo, que se usaba igual): unos 600 ms menos.
  - Ocultar o devolver la barra de tareas de Windows se hace en otro hilo, así el dock y la barra no esperan al Explorador: unos 650 ms menos.
- Vantel anota en vantel.log cuánto tardó cada parte del arranque.

### Idiomas
- Todos los textos nuevos están en los 8 idiomas (español, inglés, portugués, chino, ruso, alemán, francés y japonés).

## 1.0.12 - Dock y notificaciones
- El dock vuelve a aparecer al apretar la tecla Windows con un juego en pantalla completa (con el menú de Vantel o el de Windows), para cerrar apps desde ahí.
- Las insignias del dock ya no quedan pegadas: al abrir una app se dan por vistas sus notificaciones.
- Borrar notificaciones desde la barra también las borra de Windows.
- Las notificaciones llegan al instante (Vantel las lee cuando Windows avisa, sin esperar).

## 1.0.11 - Vuelve Google
- Vuelve "Conectar con Google" en el calendario: las versiones 1.0.9 y 1.0.10 salieron compiladas sin las credenciales de Google y mostraban "Esta versión de Vantel no trae credenciales de Google".
- Incluye todo lo de la 1.0.10 (barra solo en el escritorio y espacio automático para las ventanas).

## 1.0.10 - Barra solo en el escritorio
- Nueva opción "Solo en el escritorio" (Configurar > Comportamiento): la barra queda debajo de las ventanas y se ve al ir al escritorio. Ctrl+Alt+B la trae al frente sin ir al escritorio; otra vez (o al activar otra ventana) vuelve al fondo. Con esta opción la barra no reserva espacio.
- El espacio para las ventanas ahora es automático: las ventanas maximizadas empiezan justo en el borde de la barra, sin hueco ni quedar tapadas, y se acomodan solas al cambiar la barra (sin reiniciar Vantel ni cerrar apps). Se quitó el "Ajuste del espacio para las ventanas" manual. Antes, con ese ajuste distinto de 0, Vantel rehacía la barra cada 5 segundos (de ahí los saltos y el retraso al navegar).

## 1.0.9 - Arreglos de dock, barra y escritorio
- El dock aparece al abrir el buscador con la tecla Windows, aunque esté oculto o haya un juego en pantalla completa, para poder cerrar apps desde ahí. Con el dock oculto, el menú ya no queda tapado por él.
- La barra superior se vuelve a ocultar al regresar a un juego en pantalla completa (ya no la confunden el dock, las ventanas de Vantel, los overlays de Discord, NVIDIA o Steam ni las ventanitas "siempre encima").
- Íconos del dock más nítidos: se usa la imagen grande del ícono en vez de agrandar la chica.
- Los íconos del escritorio ocultos desde Windows ya no reaparecen al cambiar opciones de Vantel ni al reservar espacio.
- "No tapar las ventanas" se aplica al tiro, sin reiniciar.
- "Ajuste del espacio para las ventanas" se aplica al soltar el control, sin hacer saltar las ventanas.

## 1.0.8 - Prueba de actualización automática
- Solo cambia el número de versión, para probar que Vantel se actualiza solo desde GitHub.
- El instalador toma la versión y el exe como parámetros.

## 1.0.7 - Estante de arrastre
- Nuevo widget "Estante de arrastre": guarda por un rato archivos, textos y enlaces. Se suelta algo sobre el widget o se deja encima y el panel se abre solo. Desde el panel se arrastran a otra app.
- Guarda solo referencias, no copia archivos. Hasta 20 elementos, con botón Vaciar. No envía nada a internet.
- Viene apagado. Se activa en Configurar > Portapapeles, donde también se elige si se vacía al cerrar Vantel (por defecto sí).
- Una ventana maximizada ya no se toma como pantalla completa (la barra quedaba oculta).
- Soltar el mouse después de arrastrar ya no cuenta como clic.

## 1.0.3 - Discord en Configurar
- Apoyar Vantel: tarjeta "Comunidad en Discord" con botón para unirse.
- Tus datos: enlace "Pedir ayuda en Discord" junto a "Copiar reporte".
- Acerca de: enlace a Discord.

## 1.0.2 - Actualizaciones desde GitHub
- Vantel busca versiones nuevas en los releases de GitHub (vastadev/vantel), al abrir y cada 4 horas. No envía ningún dato propio.
- Cada release lleva Vantel-Setup.exe y su firma Vantel-Setup.exe.sig. Sin firma válida y sha256 correcto no se instala nada.
- Si GitHub no responde o limita las consultas, la app no muestra errores.
- Se quita el servidor propio, los canales y las actualizaciones obligatorias.
- Se quita el pedido remoto de reportes de soporte. Nuevo botón "Copiar reporte" en Tus datos, para pegarlo cuando pides ayuda.
- firmar-release.py ahora genera el archivo .sig.

## 1.0.1 - Dock ocultable
- El dock puede ocultarse solo: aparece al llevar el mouse al borde de abajo, encima de las ventanas, y se esconde al salir. Oculto no reserva espacio. Por defecto sigue siempre visible.
- El dock puede ir en todos los monitores o solo en uno elegido. Si ese monitor se desconecta, pasa al principal.

## 1.0.0 - Primera version estable, en 8 idiomas
- Vantel ahora esta en ingles (predeterminado), espanol, portugues (Brasil), chino simplificado, ruso, aleman, frances y japones. Se elige en el instalador y se cambia en Configurar > Idioma.
- El instalador pide el idioma y deja el elegido para el primer arranque de la app.
- Los accesos del menú Inicio (Configurar y Desinstalar) aparecen en el idioma elegido al instalar.
- El reloj de la barra, el calendario y los días de las alarmas muestran días, meses y a. m./p. m. en el idioma elegido.
- El buscador de actualizaciones acepta las descargas publicadas en GitHub (vastadev/vantel).
- Corregido: el enlace del repo en Configurar y en el README apunta a github.com/vastadev/vantel.

## 0.4.0 — Vantel gratis y con código visible
- El código se publica para leerlo y auditarlo, bajo la Licencia de Código Visible de Vantel (no es open source).
- Se eliminan los planes: todas las funciones (temas, fondos, dock, productividad, portapapeles, íconos, sonidos, perfiles y escritorios) son gratis para todos.
- Nueva sección **Apoyar Vantel** en Configurar.
- Se eliminan las cuentas, el respaldo en la nube, las valoraciones y la vinculación con Discord. Vantel ya no guarda datos en ningún servidor.
- Nueva sección **Tus datos**: exportar e importar la configuración (y opcionalmente notas, tareas y portapapeles) en un archivo `.vantel`.
- Google Calendar se conecta directo entre el PC y Google.
- Las credenciales de Google ya no van en el código: se inyectan al compilar.
- Corregido: el botón del reloj ahora dice "Conectar con Google" y abre el permiso de Google (antes abría una sección que ya no existía).
- Enlaces de donación (Ko-fi y Mercado Pago de Vasta) en `.github/FUNDING.yml`, botones de donación directos en la sección Apoyar de Configurar y comentarios viejos de Premium limpiados.

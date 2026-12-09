# Cambios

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

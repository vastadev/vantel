# Seguridad

Si encuentras una vulnerabilidad, no abras un issue público: escribe a hola@capataz.cl con los detalles. Respondemos lo antes posible.

## Cómo comprobar una descarga

Cada versión publica `Vantel-Setup.exe` y, al lado, `Vantel-Setup.exe.sig` con su SHA-256. En PowerShell:

```powershell
Get-FileHash .\Vantel-Setup.exe
```

El resultado tiene que ser igual a la línea `sha256=` del archivo `.sig`.

## Las dos firmas

| | Ed25519 | Authenticode |
|---|---|---|
| Quién la revisa | Vantel, antes de instalar una actualización | Windows, SmartScreen y los antivirus |
| Qué asegura | Que la actualización la publicó el autor, aunque alguien tome la cuenta de GitHub | Quién es el publicador y que el archivo no cambió |
| Dónde está la clave | Solo en el PC del autor, nunca en este repositorio | En SignPath |
| Estado | En uso | Preparada en `.github/workflows/release.yml`; falta activar SignPath |

Ninguna reemplaza a la otra. El orden importa: firmar con Authenticode cambia el archivo, así que la firma Ed25519 se hace **al final**, sobre el instalador que ya salió firmado.

## Qué hace Vantel en el equipo

Vantel es una barra, un dock y un explorador, así que se integra mucho con Windows. Todo es por usuario y se deshace al apagarlo o al desinstalar. La única parte que pide permiso de administrador es Vantel Cleaner, y solo en el momento de aplicar un cambio o limpiar una carpeta de Windows.

- **Instalación:** en `%LOCALAPPDATA%\Programs\Vantel`. La configuración va en `%APPDATA%\Vantel`.
- **Inicio con Windows:** un valor en `HKCU\...\CurrentVersion\Run`, solo si dejas marcada la casilla. No hay servicios de Windows.
- **Tareas programadas:** solo Vantel Mail las usa, y solo cuando hacen falta: una revisa el correo nuevo con Mail cerrado, si lo activas, y otra manda un envío programado a su hora (`src/mail/avisos.rs`). Se quitan solas cuando ya no hay nada esperando, y al desinstalar.
- **Guardián:** un segundo proceso que vuelve a abrir la barra si se cae (`src/guardian.rs`). Termina al elegir Salir.
- **Teclado:** un gancho de bajo nivel que solo mira las combinaciones de Vantel: la tecla Windows, Win+E, Win+Shift+S, Imprimir pantalla, la lista de atajos y las teclas de volumen (`src/menu_inicio.rs`). No guarda ni envía lo que se escribe.
- **Portapapeles:** el historial queda en tu equipo. Lo que un gestor de contraseñas marca como privado no entra.
- **Pantalla:** se captura solo cuando pides una captura, una grabación o eliges un color.
- **Explorador y avisos de Windows:** si lo activas, Vantel abre las carpetas en lugar del Explorador y calla los avisos duplicados. Son valores en `HKCU` que se devuelven a como estaban.
- **Vantel Cleaner:** borra archivos temporales y cambia ajustes, servicios y tareas de Windows solo cuando lo eliges y lo confirmas. Guarda cómo estaba cada cosa para devolverla, y puede crear antes un punto de restauración. No apaga el antivirus, el firewall, SmartScreen ni el control de cuentas: solo explica qué hacen (`src/limpiador/ajustes_win.rs`).
- **Extensión del navegador:** habla con Vantel por el canal que los navegadores tienen para eso (native messaging). Se registra en `HKCU` solo si la activas en Descargas.
- **Cámara y micrófono:** la cámara se prende solo con el botón del espejo del notch, y el micrófono solo al grabar con él. Para avisar qué app los usa, Vantel lee lo que Windows ya anota.
- **Otros programas:** Vantel los cierra solo cuando se lo pides, o al desinstalarlos. No lee ni escribe la memoria de otros procesos ni inyecta código.
- **Internet:** cada servicio, cuándo se usa y qué recibe está en [PRIVACY.md](PRIVACY.md#política-de-privacidad). Sin telemetría.

## Falsos positivos

Si tu antivirus detecta Vantel, abre un issue con el nombre del antivirus, el de la detección y el SHA-256 del archivo. Con eso se envía la muestra a su laboratorio. No desactives el antivirus por pedido nuestro.

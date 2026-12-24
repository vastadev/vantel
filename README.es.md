<div align="center">

<img src="assets/logo/vantel-logo-verde-negro-1024.png" width="120" alt="Logo de Vantel">

# Vantel

**Barra, dock y las apps que elijas para Windows 10 y 11, en una sola instalación liviana.**<br>
Gratis y de código abierto.

<br>

<a href="https://github.com/vastadev/vantel/releases/latest/download/Vantel-Setup.exe"><img src="https://img.shields.io/badge/%E2%AC%87%20Descargar%20Vantel%20para%20Windows-2EDE96?style=for-the-badge&labelColor=0A110F&color=2EDE96" alt="Descargar Vantel para Windows" height="44"></a>

<sub>Windows 10 y 11 &nbsp;·&nbsp; un instalador, 8 idiomas</sub>

<br>

![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-30363D?style=flat-square)
![Hecho en Rust](https://img.shields.io/badge/Rust-30363D?style=flat-square&logo=rust&logoColor=white)
![Licencia: GPL v3](https://img.shields.io/badge/Licencia-GPL%20v3-30363D?style=flat-square)
[![Última versión](https://img.shields.io/github/v/release/vastadev/vantel?style=flat-square&color=2EDE96&labelColor=0A110F)](https://github.com/vastadev/vantel/releases/latest)

[Sitio](https://vantel.capataz.cl) &nbsp;·&nbsp; [Versiones](https://github.com/vastadev/vantel/releases) &nbsp;·&nbsp; [Apoyar el proyecto](https://vantel.capataz.cl/#apoyar) &nbsp;·&nbsp; [Discord](https://discord.gg/8QFywycv9D) &nbsp;·&nbsp; [Read in English](README.md)

</div>

---

## Qué trae

| | |
|---|---|
| **Notch** | Wi-Fi, sonido, brillo, agenda, ventanas y música en un panel arriba al centro. |
| **Barra y dock** | Widgets, temas, íconos y fondos animados. El dock puede reemplazar la barra de tareas. |
| **Menú Inicio y buscador** | Apps, archivos, cuentas y conversiones con Alt + Espacio. |
| **Vantel Archivos** | Pestañas, doble panel, vista previa, etiquetas y comprimidos que se abren como carpetas. |
| **Captura y grabación** | Zona, ventana o pantalla: anotar, copiar el texto o grabar en MP4 con sonido y micrófono. |
| **Vantel Mail** | Correo de cualquier proveedor (IMAP, SMTP y JMAP): bandeja unificada, conversaciones, reglas, posponer, envío programado y búsqueda al instante. |
| **Vantel Descargas** | Varias conexiones, torrents, magnet y carpetas de la nube. |
| **Vantel Video y Música** | Subtítulos, letras sincronizadas, listas y radios. |
| **Vantel Imágenes** | Tus fotos se abren al instante: gira, copia y envía a otra app. |
| **Vantel PDF y Notas** | Leer, editar, firmar, unir y comprimir PDF. Bloc de notas con pestañas. |
| **Convertir y comprimir** | Imágenes, video, audio, tablas y documentos, sin subir nada. ZIP, 7z y más. |
| **Enviar a…** | Pasa archivos, capturas y texto entre las apps de Vantel: a un correo, una nota, un pendiente, el calendario o el estante. |
| **Tu equipo** | Administrador de tareas, actualizador de programas, desinstalador y uso del disco. |
| **Productividad** | Alarmas, pomodoro, tareas, portapapeles con historial y Google Calendar. |

Todo está disponible para todos.

## Por qué una sola instalación

- **Tú eliges qué instalar.** Agrega o quita apps después desde Ajustes.
- **Un programa de unos 28 MB** en lugar de una docena con sus instaladores y actualizadores.
- **Rust y tarjeta gráfica.** Las ventanas no llevan un navegador por dentro.
- **Cada app corre solo mientras la usas.** Al cerrarla, devuelve su memoria. No instala servicios de Windows.
- **Tus archivos se procesan en tu PC**: convertir, firmar o comprimir no sube nada a internet.

## Tus datos se quedan contigo

Sin cuentas ni nube: tus datos viven en tu PC y puedes exportar tu configuración a un archivo `.vantel` para llevarla a otro equipo.

Vantel no manda datos de uso. Se conecta a internet solo para lo que hace cada función: buscar actualizaciones (de Vantel y de tus programas), el clima, el soporte cuando tú lo pides, lo que bajas en Descargas, las letras, radios y música libre en Música y, si lo activas, Google Calendar (directo entre tu PC y Google). La [política de privacidad](PRIVACY.md#política-de-privacidad) detalla cada servicio.

## Instalar

1. [Descarga el instalador](https://github.com/vastadev/vantel/releases/latest/download/Vantel-Setup.exe).
2. Ejecútalo y elige tu idioma.

Las actualizaciones se verifican con firma Ed25519 antes de instalarse.

### Si Windows bloquea la instalación

- **"Windows protegió tu PC" (SmartScreen):** pulsa **Más información** y luego **Ejecutar de todos modos**.
- **"Smart App Control" (Windows 11)** bloquea el instalador y **no tiene botón de excepción**. La única forma es desactivarlo: Seguridad de Windows > Control de aplicaciones y del navegador > Configuración de Smart App Control > Desactivado. Es decisión tuya. En las actualizaciones recientes de Windows 11 puedes volver a activarlo después; en versiones antiguas, reactivarlo exige reinstalar Windows.
- **Por qué pasa:** el instalador aún no tiene firma de publicador de pago, así que Windows no lo conoce. El código es público para que lo revises, y cada versión publica junto al instalador un archivo `Vantel-Setup.exe.sig` con su SHA256 para que compruebes tu descarga (PowerShell: `Get-FileHash .\Vantel-Setup.exe`).

## Apoyar

Vantel lo mantiene una persona. Si te sirve, puedes [hacer una donación](https://vantel.capataz.cl/#apoyar): paga horas de desarrollo, la firma del instalador y el servidor de actualizaciones. Donar no desbloquea nada; todo ya es tuyo.

<p align="center">
<a href="https://ko-fi.com/vastadev"><img src="https://img.shields.io/badge/Ko--fi-Inv%C3%ADtame%20un%20caf%C3%A9-FF5E5B?style=for-the-badge&logo=ko-fi&logoColor=white" alt="Ko-fi" height="40"></a>
&nbsp;
<a href="https://link.mercadopago.cl/vastadev"><img src="https://img.shields.io/badge/Mercado%20Pago-Chile%20y%20Latam-009EE3?style=for-the-badge&logo=mercadopago&logoColor=white" alt="Mercado Pago" height="40"></a>
<a href="https://discord.gg/8QFywycv9D"><img src="https://img.shields.io/badge/Discord-%C3%9Anete%20a%20la%20comunidad-5865F2?style=for-the-badge&logo=discord&logoColor=white" alt="Discord" height="40"></a>
</p>

☕ **[Ko-fi](https://ko-fi.com/vastadev)**: un café, sin cuenta.<br>
💙 **[Mercado Pago](https://link.mercadopago.cl/vastadev)**: para Chile y Latam.<br>
💬 **[Discord](https://discord.gg/8QFywycv9D)**: dudas, ideas y ayuda.

También ayuda mucho dejar una ⭐, reportar errores y compartirlo.

## Contribuir

Issues y pull requests son bienvenidos. Lee [CONTRIBUTING.md](CONTRIBUTING.md).

## Licencia

Vantel es software libre bajo la [GNU GPL v3.0 o posterior](LICENSE): puedes usarlo, estudiarlo, compartirlo y modificarlo, y cualquier versión que distribuyas también debe ser GPL con su código fuente.

El nombre "Vantel" y sus logos no están cubiertos por la licencia: si publicas una versión modificada, usa otro nombre y logo (ver [MARCA.md](MARCA.md)). Los íconos incluidos mantienen sus propias licencias (ver `assets/iconos/licencias`).

## Política de firma de código (Code signing policy)

Firma de código gratuita de [SignPath.io](https://signpath.io), con certificado de [SignPath Foundation](https://signpath.org).

- Desarrollo y revisión: [vastadev](https://github.com/vastadev)
- Aprobación de firmas: [vastadev](https://github.com/vastadev)
- Política de privacidad: [PRIVACY.md](PRIVACY.md#política-de-privacidad)

**Estado actual:** las versiones todavía no van firmadas. Esta política se aplicará cuando SignPath Foundation apruebe el proyecto. Mientras tanto, en [SECURITY.md](SECURITY.md) se explica cómo comprobar una descarga.

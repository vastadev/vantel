<div align="center">

<img src="assets/logo/vantel-logo-verde-negro-1024.png" width="120" alt="Logo de Vantel">

# Vantel

**Barra superior, dock, menú Inicio y fondos animados para Windows 10 y 11.**<br>
Gratis y con el código a la vista.

<br>

<a href="https://github.com/vastadev/vantel/releases/latest/download/Vantel-Setup.exe"><img src="https://img.shields.io/badge/%E2%AC%87%20Descargar%20Vantel%20para%20Windows-2EDE96?style=for-the-badge&labelColor=0A110F&color=2EDE96" alt="Descargar Vantel para Windows" height="44"></a>

<sub>Windows 10 y 11 &nbsp;·&nbsp; un instalador, 8 idiomas</sub>

<br>

![Windows 10 | 11](https://img.shields.io/badge/Windows-10%20%7C%2011-30363D?style=flat-square)
![Hecho en Rust](https://img.shields.io/badge/Rust-30363D?style=flat-square&logo=rust&logoColor=white)
![Licencia: código visible](https://img.shields.io/badge/Licencia-C%C3%B3digo%20visible-30363D?style=flat-square)
[![Última versión](https://img.shields.io/github/v/release/vastadev/vantel?style=flat-square&color=2EDE96&labelColor=0A110F)](https://github.com/vastadev/vantel/releases/latest)

[Sitio](https://vantel.capataz.cl) &nbsp;·&nbsp; [Versiones](https://github.com/vastadev/vantel/releases) &nbsp;·&nbsp; [Apoyar el proyecto](https://vantel.capataz.cl/#apoyar) &nbsp;·&nbsp; [Discord](https://discord.gg/8QFywycv9D) &nbsp;·&nbsp; [Read in English](README.md)

</div>

---

## Qué trae

| | |
|---|---|
| **Barra superior** | Reloj y calendario, CPU, GPU, RAM, discos, red, Wi-Fi, batería, volumen, Bluetooth, brillo, multimedia, clima, bandeja y más. |
| **Dock** | Dock propio que reemplaza la barra de tareas de Windows. |
| **Menú Inicio y lanzador** | Buscador y apps ancladas. |
| **Fondos animados** | 10 estilos, video, imagen o carpeta que rota. |
| **Temas** | Temas completos, íconos por widget y colores propios. |
| **Productividad** | Notas, tareas, alarmas, pomodoro, visor de procesos y Google Calendar. |
| **Portapapeles** | Historial con imágenes, archivos y elementos fijados. |
| **Y además** | Escritorios virtuales, notificaciones propias y perfiles de arranque. |

Todo está disponible para todos.

## Tus datos se quedan contigo

Sin cuentas ni nube: tus datos viven en tu PC y puedes exportar tu configuración a un archivo `.vantel` para llevarla a otro equipo.

Vantel solo se conecta a internet para buscar actualizaciones, para el soporte cuando tú lo pides, para el clima y, si lo activas, para Google Calendar (directo entre tu PC y Google).

## Instalar

1. [Descarga el instalador](https://github.com/vastadev/vantel/releases/latest/download/Vantel-Setup.exe).
2. Ejecútalo y elige tu idioma.

Las actualizaciones se verifican con firma Ed25519 antes de instalarse.

### Si Windows bloquea la instalación

- **"Windows protegió tu PC" (SmartScreen):** pulsa **Más información** y luego **Ejecutar de todos modos**.
- **"Smart App Control" (Windows 11)** bloquea el instalador y **no tiene botón de excepción**. La única forma es desactivarlo: Seguridad de Windows > Control de aplicaciones y del navegador > Configuración de Smart App Control > Desactivado. Es decisión tuya. En las actualizaciones recientes de Windows 11 puedes volver a activarlo después; en versiones antiguas, reactivarlo exige reinstalar Windows.
- **Por qué pasa:** el instalador aún no tiene firma de publicador de pago, así que Windows no lo conoce. El código es público para que lo revises, y puedes comprobar tu descarga con el SHA256 de `Vantel-Setup.exe` 1.0.0 (PowerShell: `Get-FileHash .\Vantel-Setup.exe`):

```
bbc793c842cb12ed093b0d5597a4e9354176fd479d2069db51c599546849c976
```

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

**Vantel no es open source.** El código se publica para que puedas leerlo y auditarlo, bajo la [Licencia de Código Visible de Vantel](LICENSE).

| | |
|---|---|
| ✅ | Usar gratis los instaladores oficiales, en casa o en el trabajo. |
| ✅ | Leer y revisar el código; compilarlo localmente para verificarlo o para contribuir. |
| ✅ | Enviar issues y pull requests. |
| ❌ | Modificarlo para crear otras versiones, redistribuirlo o reutilizarlo en otros proyectos. |
| ❌ | Usar el nombre o el logo de Vantel. |

Para permisos especiales: hola@capataz.cl. Los íconos incluidos mantienen sus propias licencias (ver `assets/iconos/licencias`).

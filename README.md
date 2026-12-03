<p align="center"><img src="assets/logo/logo_1024.png" width="96" alt="Vantel"></p>

<h1 align="center">Vantel</h1>

<p align="center">
Barra superior, dock, menú Inicio y fondos animados para Windows 10 y 11.<br>
<b>Gratis, sin candados y con el código a la vista.</b>
</p>

<p align="center">
<a href="https://vantel.capataz.cl">Sitio</a> ·
<a href="https://github.com/bastianarellano/vantel/releases/latest">Descargar</a> ·
<a href="https://vantel.capataz.cl/#apoyar">Apoyar el proyecto</a>
</p>

---

## Qué trae

- **Barra superior** con reloj y calendario, CPU, GPU, RAM, discos, red, Wi-Fi, batería, volumen, Bluetooth, brillo, multimedia, clima, bandeja y más.
- **Dock** propio que reemplaza la barra de tareas de Windows.
- **Menú Inicio y lanzador** con buscador y apps ancladas.
- **Fondos animados** (10 estilos), video, imagen o carpeta que rota.
- **Temas** completos, íconos por widget y colores propios.
- **Productividad**: notas, tareas, alarmas, pomodoro, visor de procesos y Google Calendar.
- **Portapapeles** con historial, imágenes, archivos y elementos fijados.
- Escritorios virtuales, notificaciones propias, perfiles de arranque.

Todo está disponible para todos. Sin cuentas ni nube: tus datos viven en tu PC y puedes exportar tu configuración a un archivo `.vantel` para llevarla a otro equipo.

Vantel solo se conecta a internet para buscar actualizaciones, para el soporte cuando tú lo pides, para el clima y, si lo activas, para Google Calendar (directo entre tu PC y Google).

## Instalar

Descarga el instalador desde [Releases](https://github.com/bastianarellano/vantel/releases/latest). Las actualizaciones se verifican con firma Ed25519 antes de instalarse.

## Compilar

Solo para verificar el código o preparar una contribución (ver [Licencia](#licencia)). Requiere Rust estable (MSVC) en Windows.

```powershell
cargo build --release
```

El ejecutable queda en `target\release\vantel.exe`. La configuración vive en `%APPDATA%\Vantel\config.toml`.

**Google Calendar (opcional):** crea un ID de cliente OAuth tipo *App de escritorio* en Google Cloud y compila con:

```powershell
$env:VANTEL_GOOGLE_ID="tu-id.apps.googleusercontent.com"; $env:VANTEL_GOOGLE_SECRETO="tu-secreto"; cargo build --release
```

Sin esas variables, Vantel funciona igual y cada quien puede poner sus credenciales en Configurar.

**Instalador:** `installer/vantel.iss` con [Inno Setup](https://jrsoftware.org/isinfo.php).

## Apoyar

Vantel lo mantiene una persona. Si te sirve, puedes [hacer una donación](https://vantel.capataz.cl/#apoyar): paga horas de desarrollo, la firma del instalador y el servidor de actualizaciones. Donar no desbloquea nada; todo ya es tuyo.

También ayuda mucho dejar una ⭐, reportar errores y compartirlo.

## Contribuir

Lee [CONTRIBUTING.md](CONTRIBUTING.md). Issues y pull requests son bienvenidos.

## Licencia

**Vantel no es open source.** El código se publica para que puedas leerlo y auditarlo, bajo la [Licencia de Código Visible de Vantel](LICENSE).

- ✅ Usar gratis los instaladores oficiales, en casa o en el trabajo.
- ✅ Leer y revisar el código; compilarlo localmente para verificarlo o para contribuir.
- ✅ Enviar issues y pull requests.
- ❌ Modificarlo para crear otras versiones, redistribuirlo o reutilizarlo en otros proyectos.
- ❌ Usar el nombre o el logo de Vantel.

Para permisos especiales: hola@capataz.cl. Los íconos incluidos mantienen sus propias licencias (ver `assets/iconos/licencias`).

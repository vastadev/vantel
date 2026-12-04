# Contribuir a Vantel

¡Gracias por querer ayudar!

## Antes de empezar
- Para cambios grandes, abre primero un issue y conversemos el enfoque.
- El código y los comentarios están en español; mantengamos eso.

## Flujo
1. Haz un fork en GitHub (solo para enviar el pull request) y crea una rama (`arreglo/bateria`, `idea/tema-nuevo`).
2. `cargo build --release` y `cargo clippy` sin errores nuevos.
3. Prueba en Windows 10 u 11, idealmente con más de un monitor y escala distinta de 100 %.
4. Abre el pull request explicando qué cambia y cómo lo probaste (capturas si es visual).

## Compilar
Solo para verificar el código o preparar una contribución (ver [LICENSE](LICENSE)). Requiere Rust estable (MSVC) en Windows.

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

## Ideas para empezar
- Temas y estilos de fondo nuevos (`tema.rs`, `fondo_vivo.rs`).
- Traducciones.
- Widgets nuevos (`config::CATALOGO`).

## Licencia
Al enviar un aporte confirmas que es obra tuya y le otorgas a capataz.cl una licencia perpetua e irrevocable para usarlo, modificarlo y distribuirlo como parte de Vantel (ver el punto 3 de [LICENSE](LICENSE)).

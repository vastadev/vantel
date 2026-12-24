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
Requiere Rust estable (MSVC) en Windows.

```powershell
cargo build --release
```

Para que una app pueda mandar o recibir cosas de otra, usa `src/enviar.rs`: arma un `Paquete` y agrega `enviar::submenu`
(Direct2D) o `enviar::menu` (egui). Ahí mismo está cómo sumar un destino.

El ejecutable queda en `target\release\vantel.exe`. La configuración vive en `%APPDATA%\Vantel\config.toml`.

**Google Calendar (opcional):** crea un ID de cliente OAuth tipo *App de escritorio* en Google Cloud y compila con:

```powershell
$env:VANTEL_GOOGLE_ID="tu-id.apps.googleusercontent.com"; $env:VANTEL_GOOGLE_SECRETO="tu-secreto"; cargo build --release
```

Sin esas variables, Vantel funciona igual y cada quien puede poner sus credenciales en Configurar.

**Outlook en Vantel Mail (opcional):** Microsoft solo acepta OAuth. Registra una aplicación pública en Microsoft Entra con la redirección `http://localhost` y los permisos delegados `IMAP.AccessAsUser.All`, `SMTP.Send` y `offline_access`, y compila con `VANTEL_MICROSOFT_ID`. No lleva secreto.

**Inicio de sesión de Google en Vantel Mail (opcional):** usa un cliente OAuth distinto del de Calendar, con `VANTEL_GMAIL_ID` y `VANTEL_GMAIL_SECRETO`. Pide el permiso restringido `https://mail.google.com/`, que exige otra verificación de Google. Sin él, Gmail funciona con una contraseña de aplicación. Sin estas variables, cada quien puede poner sus datos al conectar la cuenta. La arquitectura está en [docs/vantel-mail.md](docs/vantel-mail.md).

**Instalador:** `installer/vantel.iss` con [Inno Setup](https://jrsoftware.org/isinfo.php).

## Ideas para empezar
- Temas (una línea en `COLECCION`, `temas_propios.rs`) y estilos de fondo nuevos (`fondo_vivo.rs`).
- Una app o función nueva se declara en `modulos.rs` y en `[Components]` de `installer/vantel.iss`.
- Traducciones.
- Widgets nuevos (`config::CATALOGO`).

## Licencia
Al enviar un aporte aceptas que se publique bajo la misma licencia del proyecto, GPL-3.0-or-later (ver [LICENSE](LICENSE)).

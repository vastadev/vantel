# Auditoría de seguridad y falsos positivos

17 de diciembre de 2026, sobre Vantel 2.0.1.

**Estado:** las causas confirmadas que dependían del código están corregidas. La más importante, la falta de firma Authenticode, sigue abierta. **En VirusTotal pasó de 5 a 4 detecciones de 69:** los falsos positivos no están resueltos.

## 1. Diagnóstico

La auditoría no encontró código malicioso, empaquetado ni ofuscado, inyección en otros procesos, servicios ni tareas programadas. Los cinco motores dan nombres genéricos, y ninguno explica su motivo, así que la relación entre cada hallazgo y cada motor es una hipótesis.

| Motor | Detección | Explicación más probable (hipótesis) |
|---|---|---|
| Kaspersky | `UDS:Trojan.Win32.Agent` | Veredicto de su nube: archivo nuevo, sin firma y con pocas descargas |
| Skyhigh | `BehavesLike.Win32.ObfuscatedPoly.wc` | El instalador es 93 % datos comprimidos (entropía 8,00), que se parecen a un archivo cifrado |
| DeepInstinct, SecureAge, Arctic Wolf | `MALICIOUS`, `Malicious`, `Unsafe` | Modelos estadísticos: sin firma, sin datos de versión y con cadenas propias de un «dropper» |

## 2. Hallazgos

### Confirmados en el código o los binarios

| Gravedad | Hallazgo | Dónde | Por qué importa | Estado |
|---|---|---|---|---|
| Alta | Ningún binario lleva Authenticode | Todos | Sin publicador no hay reputación que se acumule entre versiones | **Pendiente** |
| Alta | El actualizador escribía un `.bat` que cerraba Vantel con `taskkill`, instalaba con `/VERYSILENT` y se borraba a sí mismo | `src/actualizacion.rs` | Es el patrón típico de un «dropper» | Corregido |
| Alta | El instalador se guardaba antes de verificarlo y no se volvía a comprobar al abrirlo | `src/actualizacion.rs` | Otro programa podía cambiarlo entremedio. Es una falla real, no solo de imagen | Corregido |
| Media | PowerShell oculto para cerrar procesos, quitar apps de la Store y expulsar unidades | `src/desinstalador.rs`, `src/sistema.rs` | Las reglas de comportamiento vigilan justo eso | Corregido |
| Media | `cmd.exe` oculto para apagar y abrir otro explorador | `src/inicio.rs` | Igual que el anterior | Corregido |
| Media | El desinstalador usaba `taskkill /F` oculto | `installer/vantel.iss` | Igual, y además cerraba las apps sin dejarlas guardar | Corregido |
| Media | El workflow de firma falló en las dos releases, en el paso de pruebas | `.github/workflows/release.yml` | Se publicaron instaladores armados a mano y sin firmar | Rehecho, sin probar en GitHub |
| Media | SignPath solo aceptaba versiones `1.*` | `.signpath/.../exe.xml` | Habría rechazado la 2.0.1 | Corregido |
| Media | El README decía que las versiones oficiales van firmadas | `README.md`, `README.es.md` | No era cierto | Corregido |
| Baja | El instalador no tenía versión, y el exe no tenía manifiesto ni suma de comprobación | `installer/vantel.iss`, `build.rs` | Metadatos ausentes que los modelos suelen mirar | Corregido |
| Baja | El exe llevaba dentro rutas del PC del autor, con el nombre de usuario | Compilación | Privacidad, y cada equipo producía un exe distinto | Corregido |

### Hipótesis que no justifican un cambio

- **Gancho de teclado, portapapeles, captura de pantalla e inicio con Windows en el mismo programa.** Puede pesar, pero son funciones de Vantel. No se tocan: se explican en `SECURITY.md`.
- **Cliente BitTorrent.** Algunos motores marcan las bibliotecas de torrents. Es parte de Descargas.
- **Compresión del instalador.** Bajarla cambiaría la entropía, pero sería tocar el archivo solo por el puntaje. Se mantiene.
- **Cambiar Inno Setup por MSI o MSIX.** No hay pruebas de que ayude sin una firma, y MSIX limitaría la integración con el Explorador.

### Nota de privacidad

`src/clima.rs` consulta `ip-api.com` sin cifrar para estimar la ciudad. El servicio se mantiene, pero ahora se explica en `PRIVACY.md` y en el instalador, se puede desactivar al instalar y no se consulta si el clima no se muestra.

## 3. Cambios

- **Actualizador.** Comprueba la firma Ed25519, descarga, compara el SHA-256 en memoria y solo entonces guarda. Antes de abrir el instalador lo vuelve a comprobar, con el archivo bloqueado contra cambios. Ya no hay `.bat`, `certutil` ni `taskkill`, y se ve el avance de la instalación.
- **Instalador.** Con `/ACTUALIZAR` espera a que Vantel cierre y lo vuelve a abrir. Si la actualización no termina, abre la versión que había. Desde la 2.0.1 instalada se sigue usando el `.bat` antiguo una última vez.
- **Cierre de programas** (`src/cierre.rs`). Usa las funciones de Windows. Las apps de Vantel se cierran normalmente, y solo se termina lo que no responde en 8 segundos.
- **Apps de la Store.** Se quitan con la API `PackageManager` de Windows.
- **Expulsar.** Usa la misma acción del menú de Windows, sin PowerShell.
- **Compilación** (`installer/compilar.ps1`). Un solo proceso para el PC y GitHub: versiones fijas de Rust e Inno Setup, SHA-256 fijo de PDFium, `SHA256SUMS.txt`, estado de las firmas y análisis con Windows Defender.
- **Workflow.** Funciona con o sin SignPath y deja claro cuándo el resultado va sin firmar. VirusTotal es opcional y solo con una clave del autor.

Todavía se usa PowerShell para listar las apps de la Store. Es solo lectura. No se quitó ninguna función ni cambió la licencia. `sha2` pasó a ser dependencia directa, pero ya venía incluida por otra.

## 4. Antes y después

| | 2.0.1 publicada | Compilación nueva |
|---|---|---|
| `Vantel-Setup.exe` | 12.572.003 bytes | 12.638.123 bytes |
| Datos de versión del instalador | Vacíos | 2.0.1 |
| Manifiesto en `vantel.exe` | No | Sí, sin pedir administrador |
| Suma de comprobación del PE en `vantel.exe` | 0 | Presente |
| `certutil`, `taskkill`, `.bat`, `Stop-Process` en `vantel.exe` | Sí | No |
| Rutas del PC del autor en `vantel.exe` | 1.176 | 0 |
| Datos comprimidos en el instalador | 93 %, entropía 8,00 | Igual |
| Authenticode | No | No |
| Windows Defender (firmas 1.467.28.0) | Sin detecciones (*) | Sin detecciones |
| VirusTotal | 5 de 69 | 4 de 69 |

(*) Se analizaron el `vantel.exe` instalado y el instalador de la 2.0.0.

### VirusTotal, motor por motor

Primer análisis de la compilación nueva: 17 de diciembre de 2026, 06:39 UTC. [Ver el resultado](https://www.virustotal.com/gui/file/756e676d93524e6f7ad69d96f077bfcd6a53022c4ee44b7a407fbe2fa62b9272/detection)

| Motor | 2.0.1 publicada | Compilación nueva |
|---|---|---|
| Kaspersky | `UDS:Trojan.Win32.Agent` | Sin detección |
| Skyhigh | `BehavesLike.Win32.ObfuscatedPoly.wc` | `BehavesLike.Win32.ObfuscatedPoly.rc` |
| DeepInstinct | `MALICIOUS` | `MALICIOUS` |
| SecureAge | `Malicious` | `Malicious` |
| Arctic Wolf | `Unsafe` | `Unsafe` |

Microsoft, ESET, BitDefender, Avast, Sophos, CrowdStrike y Trellix ENS no detectan nada. No se puede asegurar que Kaspersky dejara de detectarlo por los cambios: su veredicto viene de la nube y el archivo es recién conocido, así que puede variar. Las otras cuatro detecciones siguen pese a quitar el `.bat` y los comandos ocultos. Eso apunta a que esos motores juzgan el instalador en sí (comprimido y sin firma), aunque ninguno lo confirma.

SHA-256 de la compilación nueva:

```
756e676d93524e6f7ad69d96f077bfcd6a53022c4ee44b7a407fbe2fa62b9272  Vantel-Setup.exe
0e2b63ca1ba9c3083b99e479806f105c73fff9d92c16bfb622bf71475bd97e35  vantel.exe
```

Ese es el archivo analizado en VirusTotal. Después se agregaron la política de privacidad al instalador y la casilla de ubicación, así que el instalador actual es otro y no se ha vuelto a analizar allí. Windows Defender no detecta nada en él.

## 5. Pruebas

- 123 pruebas automáticas pasan y 15 quedan omitidas porque se corren a mano.
- Actualización real con una copia de prueba: el instalador esperó a que Vantel cerrara, instaló y lo volvió a abrir, 7 segundos después del cierre.
- Desinstalación real con la barra y Notas abiertas: no quedó nada en la carpeta. Esa prueba mostró que Notas se cerraba a la fuerza. Se corrigió, y después se comprobó aparte que cierra bien en 1,6 segundos.
- Dos compilaciones en carpetas distintas dieron el mismo `vantel.exe`. Se comprobó antes del último ajuste, no con el archivo final.

**Sin probar:**

- Expulsar una unidad USB.
- Quitar una app de la Store de verdad (solo se probó que la API responde con un paquete inexistente).
- La descarga completa desde GitHub con la versión nueva.
- El paso desde una 2.0.1 instalada.
- El workflow en GitHub. La causa de sus fallos anteriores no se conoce, porque no hubo acceso al registro. Las pruebas que dependen de sonido, gráficos o códecs ya no frenan la release, por si era eso.

## 6. Próximos pasos

1. **Firmar.** Pedir el alta en SignPath Foundation y cargar `SIGNPATH_API_TOKEN` y las tres variables. Es lo que más debería ayudar. SmartScreen puede seguir avisando un tiempo, hasta que la firma gane reputación.
2. **Correr el workflow** a mano y revisar el resultado antes de crear un tag.
3. **Analizar en VirusTotal** el instalador que se va a publicar y compararlo con el 4 de 69 de esta compilación.
4. **Enviar los falsos positivos** que queden en la versión firmada, con el SHA-256 y el enlace al código: Skyhigh, Deep Instinct, SecureAge y Arctic Wolf (y Kaspersky, si vuelve a aparecer). A Microsoft se le puede enviar por su portal aunque Defender no detecte nada.
5. **Mantener la identidad:** mismo publicador, mismo nombre de archivo y todas las releases por el workflow.
6. **Con el certificado activo,** hacer que el actualizador exija también la firma Authenticode, además de Ed25519, y firmar el desinstalador.

# Vantel 2.0 — plan

Ideas tomadas de SketchyBar, Thaw, boring.notch, Atoll y OnlySwitch, reimplementadas en Rust para Windows
(todas son GPL-3 o MIT, compatibles con la GPL-3 de Vantel; no se copia código Swift, solo funciones e ideas).

## Hecho
- Tema Vantel sobrio estilo Mac (vidrio, acento azul suave, paneles claros), barra continua + notch ("barra").
- Centro de control estilo Mac (filas con estado, sliders con título y perilla), volumen 0–100 % arreglado.
- Click-through fuera de la forma del notch; tooltips en pestañas; miniaturas de ventanas más rápidas.
- Interruptores (OnlySwitch): mantener despierto, no molestar, micrófono, modo oscuro, ocultar escritorio,
  archivos ocultos, extensiones, autoocultar barra de tareas, captura, vaciar portapapeles/papelera, bloquear.
- HUD de volumen/brillo con barra blanca fina y escala 0–100 % corregida.
- Barra limpia (sin cápsula de apps) y notch compacto con módulos estilo Mac. Los mini-gráficos se probaron y se quitaron: se veían como rayas sueltas.
- La flecha de íconos ocultos se abre sola al pasar el mouse (Thaw).
- Actividad en vivo en el notch cerrado: cuenta atrás de temporizador, pomodoro o cronómetro junto a la hora.

- Tinte adaptativo del fondo de pantalla en la barra (Thaw).
- Teclas de volumen atendidas por Vantel: no sale el aviso de Windows, el notch muestra el suyo.
- Carga de batería junto a la hora en el notch cerrado.
- Widget «Separador» para agrupar la barra (Thaw).
- Versión 2.0.0 (Cargo.toml, instalador y CHANGELOG).
- Calendario y temporizadores con preajustes: ya existían (pestañas «reloj» y «alarmas» del notch).

## Pendiente
1. Bandeja: búsqueda de íconos (Thaw). Poco útil con pocos íconos; opcional.
2. Descargas: torrent y enlaces magnet (hoy solo HTTP, HTTPS y HLS), y unir video y sonido separados.
3. Abrir un ZIP como si fuera una carpeta (hoy: lista en la vista previa y extraer).
4. Traducir las frases nuevas a portugués, chino, ruso, alemán, francés y japonés (mientras, salen en inglés).
5. Actualizador: revisar también el Python 3.12, no solo el primero del PATH.

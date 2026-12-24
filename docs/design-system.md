# Vantel Design System

Los valores con que se construye toda la interfaz de Vantel: barra, notch, dock y todas las ventanas.
El código vive en dos lugares:

- `src/tema.rs`: **color**. Cada tema define acento, texto, superficies, bordes y colores de estado.
- `src/diseno.rs`: **todo lo demás**. Separaciones, radios, alturas, letra, capas de estado, movimiento,
  profundidad y foco. Las ventanas (egui, `src/kit.rs`) y las superficies dibujadas con Direct2D usan estos
  mismos números.

## 1. Identidad cromática

### Lo que había

| Rol | Valor | Dónde |
| --- | --- | --- |
| Marca | menta `#32C371` | Vantel menta (predeterminado) |
| Marca alto contraste | menta `#30D699` | Notched |
| Fondo de marca | bosque `#0B2B1E` | muestras de escritorio, color de fondo de la barra |
| Superficies | grafito `#333338` / `#29292E` con vidrio | Vantel menta |
| Variantes | turquesa, lila, Mapple (arce) | temas opcionales |

El menta es lo reconocible de Vantel. El problema no era el color sino el resto: superficies de grafito
neutro y frío que no dialogan con el menta, el acento usado también para «elegido» (compitiendo con la
acción principal) y estados sin contraste verificado en claro.

### Tres alternativas evaluadas

**A. Vantel Original Refined.** El grafito actual con el menta desaturado a `#2FBF71`, bordes de un pelo y
contraste revisado. *Pro:* cero riesgo de reconocimiento. *Contra:* sigue siendo un gris neutro con un verde
encima; no resuelve la falta de carácter ni el modo claro.

**B. Vantel Premium.** *(elegida)*

| Rol | Oscuro | Claro |
| --- | --- | --- |
| Principal (acento) | menta `#3DD68C` | bosque `#0B7A4B` |
| Secundario (acento2) | `#8BEBC0` | `#4AAF80` |
| Datos / contraste | azul `#7DB5FF` | azul `#1F5FBF` |
| Fondo de ventana | `#121513` | `#F4F5F3` |
| Superficie de panel | `#171B19` | `#F9FAF8` |
| Tarjeta | `#1E2320` | `#FFFFFF` |
| Barra y notch | `#101311` al 84 % con vidrio | `#F7F8F6` al 84 % con vidrio |
| Texto principal | `#EDF1EE` | `#151917` |
| Texto secundario | texto al 70 % sobre el fondo | texto al 72 % |
| Bordes | blanco al 9–10 % | negro al 9 % |
| Bien / Aviso / Alerta | `#4FD18B` `#F0C05A` `#FF9B5C` | `#1A7A44` `#855400` `#A84300` |
| Peligro / Info / Extra | `#FF7A70` `#7FB2FF` `#B99BFF` | `#BC3510` `#1F5FBF` `#6B46C1` |

Los neutros llevan un dejo de verde (el bosque de la marca a muy baja saturación). No se nota como color,
pero hace que el menta pertenezca a la superficie en lugar de flotar encima. El claro no es el oscuro
invertido: es papel cálido con tarjetas blancas, y el acento baja a verde bosque para leerse como texto.

**C. Vantel Signature.** Bosque `#0B2B1E` como superficie principal, menta como acento y cobre `#D08A4E`
como secundario. *Pro:* muy reconocible. *Contra:* una superficie saturada cansa en sesiones largas
(editor, PDF, monitor), complica los colores de estado (el verde «bien» se pierde sobre verde) y el
modo claro exige un tono distinto.

### Por qué B

1. **Reconocimiento:** el menta sigue siendo el único color de marca, en el mismo tono que el original.
2. **Propósito:** el acento queda para la acción principal y lo activo; «elegido entre varios» usa una
   capa neutra (regla de los temas refinados). Así una vista tiene un solo punto de atención.
3. **Legibilidad comprobada:** las pruebas de `tema.rs` exigen texto ≥ 7:1, texto secundario, acento y
   todos los estados ≥ 4,5:1 sobre tarjetas, paneles y sobre el vidrio con blanco o negro puro detrás.
4. **Claro y oscuro diseñados por separado**, con su par para seguir el modo de Windows.
5. **Sin regresiones:** es un tema nuevo de la vía refinada. Los 14 temas de antes quedan idénticos
   (la prueba `los_otros_temas_no_cambian` lo verifica con un hash) y Mapple conserva su selector de color.

Desde la 2.6 se llama Vantel Dark y Vantel Light. Se elige en Ajustes › Apariencia › Tema: «Vantel Dark» o «Vantel Light».

### Los demás temas, llevados al mismo nivel

Cada tema moderno conserva su acento y su carácter, pero ahora sigue las reglas de Premium: neutros
teñidos con su propio acento (no gris genérico), tarjeta, seis colores de estado, vidrio denso (84–96 %)
y contraste comprobado por las mismas pruebas. Son 12 temas en la vía refinada: Notched, Vantel menta,
Mapple (2), Premium (2), turquesa, lila, fucsia, Hype, Aurora, Cumbre, Neón y Papel. Cristal, Clásico,
Fósforo y Bruto son estilos deliberados (vidrio extremo, Windows 98, terminal, neo brutalista): mantienen
su dibujo y suman superficies y estados coherentes. Los temas que respetan tus colores de Barra (Vantel
y Notched) también respetan la letra que elegiste.

## Material compartido

Una sola receta de superficie en todo Vantel: **tarjeta del tema + borde de un pelo + filo de luz arriba
en oscuro**. La usan las ventanas (`kit::marco`), las tarjetas del notch y las de los paneles de la barra.
Las ventanas de trabajo (Archivos, Notas) separan **marco** (cromo) de **contenido** (tarjeta flotante
con radio 12), y las páginas de PDF llevan elevación en capas.

## La colección y los temas propios (2.6)

`src/temas_propios.rs` arma un tema completo desde cinco colores: fondo, superficie, texto, acento y segundo
acento. Así están hechos Midnight, Graphite, Nord, Dracula, Catppuccin, Solarized, Fluent y Contrast, y los
que crea la persona. Reglas que se cumplen con cualquier entrada (hay una prueba que las combina):

- el fondo se aleja del gris medio, donde ningún texto se lee;
- texto ≥ 7:1; acento, estados y texto secundario ≥ 4,5:1 sobre tarjeta, paneles y barra;
- el texto secundario es lo más tenue que cumpla, también sobre el vidrio.

Para agregar uno: una línea en `COLECCION` y su lugar en `FAMILIAS` (`ajustes_temas.rs`).

## El armazón de las ventanas (2.7)

Lo que hace que una ventana sea de Vantel, con cualquier tema. Todo está en `src/kit.rs`:

1. `kit::lienzo(ui)`, siempre primero: pinta el marco.
2. `kit::panel_lateral(ui, "--bandera", |ui| ..)`: ícono y nombre de la app, y sus páginas con `kit::entrada`.
   En ventanas de menos de 700 px quedan solo los íconos.
3. `CentralPanel` con `kit::centro()`: la hoja del contenido. Los diálogos sin menú usan `kit::dialogo()`.
4. `kit::cabecera(ui, título, detalle, |ui| ..)`: las acciones van a la derecha.

Una acción principal por vista (`kit::primario`). Casillas con `kit::marca`, textos que pueden no caber con
`kit::recortado`, y colores para distinguir cosas (etiquetas, tipos de archivo) con `kit::tono`.

## El carácter de cada tema (`src/caracter.rs`)

Un tema no es solo una paleta. `Caracter` fija los radios, cómo se marca lo elegido, el botón principal, la
fuerza de los bordes y el tinte del marco. Una prueba impide que dos temas de la colección coincidan en todo.

| Marca | Cómo se ve | Temas |
| --- | --- | --- |
| Marca | capa neutra y una marca del acento | Vantel Dark y Light, Fluent |
| Contorno | borde del acento y un velo | Midnight, Neón |
| Sólida | bloque del acento | Graphite, Contrast, Bruto, Clásico, Fósforo |
| Plana | bloque teñido, sin borde | Nord, Cristal |
| Velo | del acento a nada, hacia la derecha | Dracula |
| Píldora | redonda y teñida | Catppuccin, Aurora |
| Filo | una línea y el texto en el acento | Solarized, Papel |

En egui se dibuja con `kit::resaltar`, `kit::rc()` (controles) y `kit::rt()` (tarjetas). En Direct2D, con
`caracter::marcar`, `caracter::principal` y `caracter::radio`. Nunca un radio o un color fijo. Donde se eligen
muchos a la vez (correos, programas) va un velo del acento con su casilla, no la marca plena.

## Barra, notch, dock y widgets (2.8)

Vantel es un instrumento de precisión. Lo que lo distingue:

1. **Barras lisas y redondas** (`src/medida.rs`): `deslizable` (volumen, brillo) es ancha, con el ícono y el valor adentro y un agarre en la punta; `avance` (música) engorda al pasar el mouse; `barra` solo informa. Los historiales son curvas suaves con su área. Los temas retro conservan su lenguaje.
2. **La cifra manda**: una medida principal por panel, grande y liviana (`Lienzo::fina`, peso 200); lo demás, en 11 a 13.
3. **Color de los controles**: `medida::relleno()` da el color elegido en Ajustes (tema, tinta o propio) para barras deslizables, palancas y botones encendidos. Nunca un blanco fijo; encima va `tema::sobre`.
4. **El acento es «ahora»**: la curva de lo que pasa, el día de hoy, el aviso más nuevo, la app en uso. Rojo y ámbar, solo si algo pasa.
5. **Pelos antes que tarjetas**: los bloques se separan con una línea y con aire. Tarjeta solo para una pieza que se toca entera (`teclado`).
6. **Nada empuja a nada**: lo que llega crece hacia abajo. `con_fila` dice qué vistas del notch comparten la fila de arriba, que se dibuja una sola vez y quieta.

`tools/iconos_mapple.py` dibuja la familia «Vantel Mapple» y arma `assets/iconos/mapple.ttf`. Son dibujos propios: no se parte de los íconos de Apple, cuya licencia no permite usarlos en Windows.

Los fondos animados no usan trazos anchos: Direct2D los calcula en el procesador (44 ms por cuadro en 4K). Las
curvas se arman con `perfil` + `a_lo_largo` (tiras de textura en la tarjeta gráfica, 0,4 ms). `cuesta_poco` lo mide.

Para revisar sin abrir Vantel: `foto_del_notch`, `foto_del_dock`, `foto_de_la_barra` (con `--ignored`) y `foto_fondos`.

## Lo que va por encima del tema (`src/aspecto.rs`)

| Ajuste | Dónde actúa |
| --- | --- |
| Acento | temas modernos, en todo Vantel |
| Transparencia y efectos | vidrio, halos y sombras, en todo Vantel |
| Movimiento reducido | todo lo que usa `accesible::sin_animacion` |
| Tamaño de la interfaz | ventanas de apps y Ajustes; barra y dock tienen su propio alto |
| Espaciado | ventanas hechas con egui; Archivos tiene su propia densidad |

Una ventana nueva hecha con `kit::abrir` ya sigue los cambios. Una con Direct2D llama a
`aspecto::seguir_ventana` y atiende `WM_ASPECTO`.

## 2. Tokens (`src/diseno.rs`)

| Grupo | Tokens |
| --- | --- |
| Espacio | `XXS 2` · `XS 4` · `S 8` · `M 12` · `L 16` · `XL 24` · `XXL 32` · `XXXL 48` |
| Radio | `CONTROL 8` · `TARJETA 12` · `PANEL 14` · `VENTANA 16` · `interno(externo, margen)` |
| Alto | `COMPACTO 28` · `CONTROL 32` · `FILA 36` · `GRANDE 40` |
| Letra | `NOTA 11.5` · `CHICO 12.5` · `CUERPO 14` · `SUBTITULO 16` · `TITULO 20` · `PORTADA 26` |
| Capas de estado | encima 6 % · presionado 11 % · elegido 9 % · control 6 % · borde 10 % · borde fuerte 20 % · apagado 40 % · velo 42 % |
| Movimiento | `RAPIDO 120 ms` (hover, foco) · `NORMAL 160 ms` (selección, interruptores) · `AMPLIO 220 ms` (paneles, diálogos) |
| Curvas | `salida` (ease-out cúbica, lo que entra) · `estandar` (ease-in-out, lo que se desplaza) |
| Elevación | 0 plano · 1 tarjeta levantada · 2 menús y tooltips · 3 diálogos |
| Foco | anillo de 2 px del acento, a 2 px del control |

Letra: **Inter Variable** (incluida en Vantel, sin depender de internet) en los temas refinados, con
**Segoe UI Variable** como respaldo y en el resto de los temas. Se evaluó usar solo Segoe UI Variable:
es excelente en Windows 11 pero en Windows 10 no existe y cae a Segoe UI, con otra métrica.

Iconos: **Phosphor** (ya incluida, versiones regular y rellena). Se evaluó Lucide: trazo parecido, pero
cambiarla obligaría a reasignar los 88 símbolos en todas las familias sin ganar coherencia; Phosphor ya
tiene grosor uniforme y versión rellena para los estados activos.

Movimiento reducido: `movimiento::dur()` devuelve 0 cuando Windows tiene apagados los efectos de
animación, y la barra de avance indeterminada se queda quieta.

## 3. Componentes compartidos (`src/kit.rs`)

Todos con estados reposo, encima, presionado, foco del teclado y desactivado, y su información de
accesibilidad.

| Componente | Función |
| --- | --- |
| Botón primario | `kit::primario` — acento sólido, una por vista |
| Botón secundario | `kit::secundario` — relleno neutro y borde de un pelo |
| Botón destructivo | `kit::destructivo` — color de peligro con letra que se lee encima |
| Botón de icono | `kit::boton_icono`, `boton_icono_de`, `boton_simbolo` — placa al pasar y al elegir |
| Botón redondo | `kit::boton_redondo` — reproducir/pausar, con halo del acento en oscuro |
| Segmentos | `kit::segmentos` — pastilla que se desliza con sombra de un píxel |
| Menú lateral | `kit::entrada` — marca de acento que crece, contador en cápsula |
| Búsqueda | `kit::buscar` — lupa dibujada que toma el acento al enfocar |
| Fila de opción | `kit::opcion` |
| Interruptor | `kit::interruptor` |
| Deslizador / línea de tiempo | `kit::linea` — perilla con sombra, foco visible |
| Barra de avance | `kit::avance` — se desliza al valor nuevo; indeterminada con curva estándar |
| Tarjeta | `kit::marco`, `kit::caja` — radio de tarjeta y borde de un pelo |
| Estado vacío | `kit::vacio` — icono sobre placa, título y explicación |
| Menús, tooltips, diálogos | visuales globales: radio de panel/ventana y sombras de elevación 2 y 3 |

## 4. Reglas

- El color sale siempre del tema, nunca escrito a mano en una ventana.
- Un solo acento por vista: la acción principal o lo activo.
- Los estados se dibujan con capas de la tinta del tema, no con colores nuevos.
- Separaciones de la escala; si un número no está en la tabla, no va.
- Ninguna animación decorativa: solo las que explican un cambio, dentro de 120–220 ms.

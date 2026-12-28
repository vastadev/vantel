"""Arma assets/iconos/apps/<estilo>.ttf: los simbolos de los botones de Archivos, PDF, Notas, Video, Imagenes
y los menus, en cada estilo de iconos de Vantel.

Lo que el estilo ya trae (carpeta, basura, reproducir…) sale de su propia fuente; lo que no (lupa, guardar,
recortar…) son dibujos propios, hechos aqui con el grosor que le va a ese estilo. Cada simbolo queda en el
mismo codigo que usa «Segoe Fluent Icons», asi las apps solo cambian de fuente.

    python tools/iconos_apps.py [lamina.png]     (necesita Pillow y fontTools)
"""
import math, re, sys
from pathlib import Path
from PIL import Image
from fontTools.ttLib import TTFont
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.transformPen import TransformPen
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.pens.cu2quPen import Cu2QuPen
from fontTools.pens.boundsPen import BoundsPen
sys.path.insert(0, str(Path(__file__).resolve().parent))
from iconos_mapple import H, contornos, simplificar, RAIZ, G

# Codigo de Segoe -> clave del estilo (con «>» si va dado vuelta de lado).
DEL_ESTILO = {
    0xE700: 'menu', 0xE708: 'luna', 0xE70D: 'chevron_abajo', 0xE70E: 'chevron_arriba', 0xE710: 'mas', 0xE713: 'ajustes', 0xE714: 'video', 0xE72C: 'reiniciar', 0xE734: 'estrella',
    0xE74D: 'basura', 0xE753: 'nube', 0xE756: 'terminal', 0xE767: 'volumen', 0xE74F: 'volumen_mute', 0xE768: 'play', 0xE769: 'pausa', 0xE76B: 'chevron_izq', 0xE76C: '>chevron_izq',
    0xE774: 'red', 0xE77F: 'portapapeles', 0xE7C3: 'documento', 0xE7F4: 'monitor', 0xE7F8: 'portatil', 0xE80F: 'casa', 0xE823: 'reloj', 0xE838: 'carpeta', 0xE88E: 'usb', 0xE892: 'anterior',
    0xE893: 'siguiente', 0xE896: 'bajada', 0xE8A5: 'documento', 0xE8A9: 'cuadricula', 0xE8B7: 'carpeta', 0xE8E5: 'carpeta', 0xE91B: 'imagen', 0xE968: 'ethernet', 0xE977: 'monitor',
    0xEA90: 'documento', 0xEB51: 'corazon', 0xEB9F: 'imagen', 0xEC4F: 'musica', 0xECAA: 'cuadricula', 0xED25: 'carpeta', 0xEDA2: 'disco', 0xF5B0: 'play', 0xF8AE: 'pausa',
}
# Grosor del trazo y si las figuras cerradas van llenas.
PESOS = {'phosphor': (6.4, 0), 'phosphor_bold': (9.4, 0), 'phosphor_fill': (8.6, 1), 'lucide': (8.2, 0), 'tabler': (8.0, 0), 'material': (8.0, 0), 'material_fill': (8.6, 1), 'fluent': (6.4, 0), 'fluent_fill': (8.4, 1),
         'mingcute': (8.2, 0), 'mingcute_fill': (8.8, 1), 'bootstrap': (6.6, 0), 'vantel': (6.4, 0), 'mapple': (8.8, 1)}

I = {}
def en(*cps):
    def f(g):
        for c in cps: I[c] = g
        return g
    return f

def caja(h, x0, y0, x1, y1, r, w, L):
    """Cuadro redondeado: lleno o solo el borde."""
    h.rr(x0, y0, x1, y1, r)
    if not L: h.rr(x0 + w, y0 + w, x1 - w, y1 - w, max(r - w, 1), 0)
def aro(h, x, y, r, w, L=0):
    h.c(x, y, r)
    if not L: h.c(x, y, r - w, 0)
def punta(h, x, y, dx, dy, w, t=15):
    """Punta de flecha en (x, y) hacia (dx, dy)."""
    px, py = -dy, dx
    h.l([(x - dx * t + px * t, y - dy * t + py * t), (x, y), (x - dx * t - px * t, y - dy * t - py * t)], w)
def flecha(h, a, b, w, t=15):
    n = math.hypot(b[0] - a[0], b[1] - a[1]); d = ((b[0] - a[0]) / n, (b[1] - a[1]) / n)
    h.l([a, b], w); punta(h, b[0], b[1], d[0], d[1], w, t)

@en(0xE721)
def lupa(h, w, L): aro(h, 42, 42, 32, w); h.l([(65, 65), (89, 89)], w)
@en(0xE8A3)
def lupa_mas(h, w, L): lupa(h, w, L); h.l([(42, 28), (42, 56)], w); h.l([(28, 42), (56, 42)], w)
@en(0xE71F)
def lupa_menos(h, w, L): lupa(h, w, L); h.l([(28, 42), (56, 42)], w)
@en(0xE8BB, 0xE711)
def cerrar(h, w, L): w = max(w, 7.5); h.l([(17, 17), (83, 83)], w); h.l([(83, 17), (17, 83)], w)
@en(0xE921)
def minimizar(h, w, L): h.l([(13, 50), (87, 50)], max(w, 8))
@en(0xE922)
def maximizar(h, w, L): caja(h, 11, 11, 89, 89, 12, max(w, 8), 0)
@en(0xE923)
def restaurar(h, w, L):
    w = max(w, 8); caja(h, 28, 10, 90, 72, 12, w, 0); h.rr(5, 23, 77, 95, 16, 0); caja(h, 10, 28, 72, 90, 12, w, 0)
@en(0xE712)
def puntos(h, w, L): [h.c(x, 50, w * 1.05) for x in (18, 50, 82)]
@en(0xE70F, 0xE8AC)
def lapiz(h, w, L):
    q = [(14, 86), (19, 63), (68, 14), (86, 32), (37, 81)]
    if L: h.p(q, 3); h.l([(58, 24), (76, 42)], 5, 0)
    else: h.l(q + [q[0]], w); h.l([(57, 25), (75, 43)], w)
@en(0xE715)
def sobre(h, w, L):
    caja(h, 8, 19, 92, 81, 10, w, L); h.l([(12, 27), (50, 56), (88, 27)], w if not L else 7, 0 if L else 1)
    if L: h.l([(8, 19), (8, 19)], 1)
@en(0xE718, 0xE840, 0xE842)
def chincheta(h, w, L):
    h.l([(50, 64), (50, 92)], w); q = [(33, 10), (67, 10), (63, 40), (78, 62), (22, 62), (37, 40)]
    h.p(q, 3) if L else h.l(q + [q[0]], w)
@en(0xE71B)
def enlace(h, w, L):
    for s in (1, -1):
        m = lambda p: (50 + s * (p[0] - 50), 50 + s * (p[1] - 50))
        h.l([m(p) for p in [(46, 34), (60, 20), (68, 16), (77, 18), (83, 25), (84, 33), (80, 41), (66, 55), (57, 58), (49, 56)]], w)
@en(0xE71E)
def real(h, w, L):
    for x in (24, 74): h.l([(x - 9, 32), (x + 2, 22), (x + 2, 78)], w)
    h.c(50, 38, w * .8); h.c(50, 62, w * .8)
@en(0xE72A)
def adelante(h, w, L): flecha(h, (13, 50), (87, 50), w, 27)
@en(0xE72B)
def atras(h, w, L): flecha(h, (87, 50), (13, 50), w, 27)
@en(0xE74A)
def arriba(h, w, L): flecha(h, (50, 87), (50, 13), w, 27)
@en(0xE72D)
def compartir(h, w, L):
    h.l([(24, 50), (74, 22)], w); h.l([(24, 50), (74, 78)], w)
    for x, y in ((24, 50), (75, 22), (75, 78)): h.c(x, y, 16, 0) if not L else 0; aro(h, x, y, 15, w, L)
@en(0xE73E, 0xE8FB)
def visto(h, w, L): h.l([(12, 53), (38, 79), (88, 24)], w * 1.12)
@en(0xE740)
def completa(h, w, L):
    for sx in (-1, 1):
        for sy in (-1, 1): h.l([(50 + sx * 16, 50 + sy * 39), (50 + sx * 39, 50 + sy * 39), (50 + sx * 39, 50 + sy * 16)], w)
@en(0xE73F)
def sin_completa(h, w, L):
    for sx in (-1, 1):
        for sy in (-1, 1): h.l([(50 + sx * 15, 50 + sy * 39), (50 + sx * 15, 50 + sy * 15), (50 + sx * 39, 50 + sy * 15)], w)
@en(0xE74E)
def guardar(h, w, L):
    q = [(14, 14), (68, 14), (86, 32), (86, 86), (14, 86)]
    if L: h.p(q, 3); h.rr(30, 14, 62, 36, 3, 0); h.rr(28, 54, 72, 86, 3, 0)
    else: h.l(q + [q[0]], w); h.l([(32, 14), (32, 35), (62, 35), (62, 14)], w); h.l([(28, 86), (28, 56), (72, 56), (72, 86)], w)
@en(0xE783)
def error(h, w, L): aro(h, 50, 50, 41, w, L); v = 0 if L else 1; h.l([(50, 28), (50, 54)], max(w, 8), v); h.c(50, 70, max(w, 8) * .7, v)
@en(0xE946)
def info(h, w, L): aro(h, 50, 50, 41, w, L); v = 0 if L else 1; h.l([(50, 47), (50, 72)], max(w, 8), v); h.c(50, 30, max(w, 8) * .7, v)
@en(0xE897)
def ayuda(h, w, L):
    aro(h, 50, 50, 41, w, L); v = 0 if L else 1; k = max(w, 7.5)
    h.l([(37, 38), (41, 30), (50, 27), (59, 30), (63, 39), (59, 46), (51, 51), (50, 58)], k, v); h.c(50, 73, k * .72, v)
@en(0xE7A7)
def deshacer(h, w, L): h.l([(34, 14), (12, 36), (34, 58)], w); h.l([(12, 36), (60, 36)], w); h.arco(60, 60, 24, -90, 90, w); h.l([(60, 84), (30, 84)], w)
@en(0xE7A6)
def rehacer(h, w, L): h.l([(66, 14), (88, 36), (66, 58)], w); h.l([(88, 36), (40, 36)], w); h.arco(40, 60, 24, -90, -270, w); h.l([(40, 84), (70, 84)], w)
@en(0xE7A8)
def recortar(h, w, L): h.l([(27, 8), (27, 73), (92, 73)], w); h.l([(8, 27), (73, 27), (73, 92)], w)
@en(0xE7AD)
def girar(h, w, L): h.arco(50, 53, 35, -50, 235, w); h.l([(74, 6), (74, 28), (52, 28)], w)
@en(0xE7B8, 0xF012)
def cajon(h, w, L):
    if L: h.rr(8, 14, 92, 36, 7); h.rr(14, 41, 86, 88, 8); h.l([(40, 55), (60, 55)], 7, 0)
    else: caja(h, 8, 14, 92, 38, 7, w, 0); h.l([(15, 38), (15, 86), (85, 86), (85, 38)], w); h.l([(40, 55), (60, 55)], w)
@en(0xE7E6)
def resaltador(h, w, L):
    q = [(28, 52), (62, 12), (88, 34), (52, 72)]
    h.p(q, 3) if L else h.l(q + [q[0]], w)
    h.l([(28, 52), (22, 70), (32, 78), (52, 72)], w); h.l([(12, 91), (88, 91)], w)
@en(0xE7F0)
def subtitulos(h, w, L):
    caja(h, 7, 18, 93, 82, 12, w, L); v = 0 if L else 1
    for x in (34, 68): h.arco(x, 50, 11, 50, 310, max(w * .9, 6.5), v)
@en(0xE7FC)
def mando(h, w, L):
    q = [(28, 28), (72, 28), (84, 38), (93, 70), (84, 78), (68, 62), (32, 62), (16, 78), (7, 70), (16, 38)]
    h.p(q, 4) if L else h.l(q + [q[0]], w); v = 0 if L else 1; k = min(w, 6.5)
    h.l([(32, 37), (32, 53)], k, v); h.l([(24, 45), (40, 45)], k, v); h.c(63, 50, 4, v); h.c(73, 41, 4, v)
@en(0xE80A)
def tabla(h, w, L):
    caja(h, 9, 14, 91, 86, 9, w, L); v = 0 if L else 1; k = w if not L else 6
    h.l([(12, 38), (88, 38)], k, v); h.l([(12, 62), (88, 62)], k, v); h.l([(38, 17), (38, 83)], k, v)
    if L: pass
@en(0xE821)
def maletin(h, w, L): caja(h, 8, 30, 92, 84, 9, w, L); h.l([(34, 30), (34, 16), (66, 16), (66, 30)], w); h.l([(12, 54), (88, 54)], w if not L else 6, 0 if L else 1)
@en(0xE89F)
def comparar(h, w, L): caja(h, 8, 14, 92, 86, 10, w, 0); h.rr(8, 14, 50, 86, 10) if L else 0; h.l([(50, 17), (50, 83)], w)
@en(0xE8A0)
def panel(h, w, L): caja(h, 8, 14, 92, 86, 10, w, 0); h.rr(60, 14, 92, 86, 10) if L else 0; h.l([(62, 17), (62, 83)], w)
@en(0xE8A1)
def presentacion(h, w, L): h.l([(7, 16), (93, 16)], w); caja(h, 14, 16, 86, 68, 5, w, L); h.l([(50, 68), (50, 80)], w); h.l([(30, 91), (50, 78), (70, 91)], w)
@en(0xE8AB)
def ancho(h, w, L): flecha(h, (50, 50), (10, 50), w, 17); flecha(h, (50, 50), (90, 50), w, 17)
@en(0xE8B1)
def azar(h, w, L):
    h.l([(8, 26), (26, 26), (64, 74), (90, 74)], w); h.l([(8, 74), (26, 74), (36, 61)], w); h.l([(54, 39), (64, 26), (90, 26)], w)
    punta(h, 92, 26, 1, 0, w, 12); punta(h, 92, 74, 1, 0, w, 12)
@en(0xE8C6)
def tijeras(h, w, L):
    for y, o in ((26, 74), (74, 26)): aro(h, 24, y, 14, w); h.l([(35, y + (8 if y < 50 else -8)), (90, o + (4 if y < 50 else -4))], w)
@en(0xE8C8)
def copiar(h, w, L): caja(h, 33, 9, 89, 68, 9, w, L); h.rr(5, 27, 72, 96, 12, 0); caja(h, 11, 32, 67, 91, 9, w, L)
@en(0xE8CB)
def ordenar(h, w, L): flecha(h, (30, 88), (30, 13), w, 17); flecha(h, (70, 12), (70, 87), w, 17)
@en(0xE8D2)
def letra(h, w, L): h.l([(13, 84), (43, 16), (73, 84)], w); h.l([(23, 61), (63, 61)], w); h.l([(78, 84), (90, 84)], w) if 0 else 0
@en(0xE8DB)
def cursiva(h, w, L): h.l([(42, 14), (78, 14)], w); h.l([(22, 86), (58, 86)], w); h.l([(61, 14), (39, 86)], w)
@en(0xE8DC)
def subrayado(h, w, L): h.l([(27, 11), (27, 46)], w); h.l([(73, 46), (73, 11)], w); h.arco(50, 46, 23, 180, 0, w); h.l([(20, 89), (80, 89)], w)
@en(0xE8DD)
def negrita(h, w, L):
    w = max(w, 10); h.l([(28, 13), (28, 87)], w); h.l([(28, 13), (52, 13)], w); h.arco(52, 31, 18, -90, 90, w); h.l([(28, 49), (57, 49)], w); h.arco(57, 68, 19, -90, 90, w); h.l([(28, 87), (57, 87)], w)
@en(0xEDE0)
def tachado(h, w, L): h.l([(74, 27), (66, 16), (50, 12), (34, 16), (27, 28), (33, 40), (50, 48)], w); h.l([(50, 48), (68, 58), (74, 70), (66, 83), (50, 88), (33, 84), (25, 72)], w); h.l([(9, 50), (91, 50)], w)
@en(0xE8EC)
def etiqueta(h, w, L):
    q = [(12, 14), (50, 14), (88, 52), (54, 87), (12, 48)]
    h.p(q, 4) if L else h.l(q + [q[0]], w); h.c(32, 33, 6.5, 0 if L else 1)
@en(0xE8EE)
def repetir(h, w, L): h.l([(15, 46), (15, 40), (21, 28), (33, 25), (82, 25)], w); punta(h, 86, 25, 1, 0, w, 14); h.l([(85, 54), (85, 60), (79, 72), (67, 75), (18, 75)], w); punta(h, 14, 75, -1, 0, w, 14)
@en(0xE8ED)
def repetir_una(h, w, L): repetir(h, w, L); h.l([(44, 43), (51, 38), (51, 62)], min(w, 7.5))
@en(0xE8EF)
def calculadora(h, w, L):
    caja(h, 17, 8, 83, 92, 10, w, L); v = 0 if L else 1; h.rr(31, 21, 69, 36, 3, v)
    for x in (35, 50, 65):
        for y in (52, 66, 79): h.c(x, y, 4.2, v)
@en(0xE8F4)
def carpeta_nueva(h, w, L):
    q = [(8, 80), (8, 19), (36, 19), (45, 30), (88, 30), (88, 46)]
    if L: h.p(q + [(88, 80)], 4); h.c(74, 72, 25, 0)
    else: h.l([(46, 80)] + q, w)
    h.l([(74, 55), (74, 91)], w); h.l([(56, 73), (92, 73)], w)
@en(0xE8FD)
def lista(h, w, L):
    for y in (22, 50, 78): h.c(15, y, w * .85); h.l([(35, y), (89, y)], w)
@en(0xE90A)
def comentario(h, w, L):
    q = [(9, 15), (91, 15), (91, 71), (44, 71), (26, 90), (26, 71), (9, 71)]
    h.p(q, 4) if L else h.l(q + [q[0]], w); v = 0 if L else 1; k = min(w, 7); h.l([(28, 35), (72, 35)], k, v); h.l([(28, 52), (56, 52)], k, v)
@en(0xE90F)
def llave(h, w, L):
    h.arco(64, 36, 23, -20, 250, w + 2); h.l([(47, 53), (18, 82)], w * 2.1); 
    if not L: h.l([(47, 53), (18, 82)], w * .35, 0)
@en(0xE943)
def codigo(h, w, L): h.l([(30, 25), (8, 50), (30, 75)], w); h.l([(70, 25), (92, 50), (70, 75)], w); h.l([(58, 15), (42, 85)], w)
@en(0xE958)
def cd(h, w, L): aro(h, 50, 50, 41, w, L); aro(h, 50, 50, 14, w) if not L else h.c(50, 50, 11, 0)
@en(0xE9A6)
def ajustar(h, w, L): caja(h, 9, 9, 91, 91, 10, w, 0); flecha(h, (46, 54), (27, 73), w, 13); flecha(h, (54, 46), (73, 27), w, 13)
@en(0xED3C)
def atras10(h, w, L): h.arco(50, 54, 36, -110, 200, w); h.l([(42, 4), (28, 20), (45, 33)], w); k = min(w, 7.5); h.l([(35, 46), (41, 42), (41, 68)], k); h.el(50, 41, 68, 69); h.el(50 + k, 41 + k, 68 - k, 69 - k, 0)
@en(0xED3D)
def adelante10(h, w, L): h.arco(50, 54, 36, -70, -380, w); h.l([(58, 4), (72, 20), (55, 33)], w); k = min(w, 7.5); h.l([(35, 46), (41, 42), (41, 68)], k); h.el(50, 41, 68, 69); h.el(50 + k, 41 + k, 68 - k, 69 - k, 0)
@en(0xEE49)
def mini(h, w, L): caja(h, 7, 14, 93, 86, 10, w, 0); h.rr(48, 46, 84, 77, 5)
@en(0xEE47)
def sin_mini(h, w, L): caja(h, 7, 14, 93, 86, 10, w, 0); flecha(h, (70, 68), (32, 36), w, 14)
@en(0xEE56)
def firma(h, w, L): h.b((8, 68), ((26, 14), (52, 6), (44, 38)), ((38, 62), (26, 78), (34, 64)), ((42, 46), (56, 46), (52, 62)), ((50, 72), (62, 66), (72, 54)), w=w); h.l([(12, 88), (88, 88)], w)
@en(0xF158)
def cubo(h, w, L):
    q = [(50, 8), (87, 28), (87, 72), (50, 92), (13, 72), (13, 28)]
    h.p(q, 3) if L else h.l(q + [q[0]], w); v = 0 if L else 1; k = w if not L else 6; h.l([(16, 30), (50, 49), (84, 30)], k, v); h.l([(50, 49), (50, 88)], k, v)

def usados():
    """Los codigos que aparecen en el programa."""
    r = set()
    for f in (RAIZ / 'src').rglob('*.rs'):
        if f == RAIZ / 'src/iconos.rs' or f.name == 'recorte.rs': continue
        r |= {int(x, 16) for x in re.findall(r'\\u\{([EF][0-9A-Fa-f]{3})\}', f.read_text(encoding='utf-8'))}
    return sorted(r - {0xFEFF, 0xFFFE, 0xE000, 0xF8FF})  # los dos ultimos son solo el rango

def main():
    rs = (RAIZ / 'src/iconos.rs').read_text(encoding='utf-8')
    claves = re.findall(r'^    \("(\w+)", "[^"]*"\),', rs[rs.index('CLAVES'):rs.index('pub const ESTILOS')], re.M)
    est = {m[1]: (m[2], [int(x, 16) for x in re.findall(r'0x([0-9A-F]+)', m[3])]) for m in re.finditer(r'id: "(\w+)".*?iconos/(\w+)\.ttf"\), cps: \[(.*?)\]', rs)}
    est['vantel'] = est['phosphor']  # solo tiene los logos y poco mas
    cps = usados(); faltan = [hex(c) for c in cps if c not in I and c not in DEL_ESTILO]
    assert not faltan and len(est) == 14, (faltan, len(est))
    sale = RAIZ / 'assets/iconos/apps'; sale.mkdir(exist_ok=True); U = 1024; hechos = {}; total = 0
    for id_, (arch, tabla_cps) in est.items():
        w, L = PESOS[id_]; f = TTFont(RAIZ / f'assets/iconos/{arch}.ttf'); gs = f.getGlyphSet(); cm = f.getBestCmap(); upm = f['head'].unitsPerEm
        glifos = {'.notdef': TTGlyphPen(None).glyph()}; mapa = {}
        for c in cps:
            pen = TTGlyphPen(None); n = f'u{c:04X}'
            if c in DEL_ESTILO:
                k = DEL_ESTILO[c]; g = gs[cm[tabla_cps[claves.index(k.lstrip('>'))]]]; b = BoundsPen(gs); g.draw(b); x0, y0, x1, y1 = b.bounds
                e = U / upm; e = min(e, U * .94 / max(x1 - x0, y1 - y0)); s = -e if k[0] == '>' else e
                t = (s, 0, 0, e, U / 2 - s * (x0 + x1) / 2, 384 - e * (y0 + y1) / 2)
                r = DecomposingRecordingPen(gs); g.draw(r); q = Cu2QuPen(pen, 1.0, reverse_direction=k[0] == '>'); r.replay(TransformPen(q, t))
            else:
                if (c, w, L) not in hechos:
                    h = H(); I[c](h, w, L); hechos[c, w, L] = [simplificar(x) for x in contornos(h.i)]
                for x in hechos[c, w, L]:
                    if len(x) < 3: continue
                    p = [(round(a * U / G), round((G - b) * U / G) - 128) for a, b in x]
                    pen.moveTo(p[0]); [pen.lineTo(q) for q in p[1:]]; pen.closePath()
            glifos[n] = pen.glyph(); mapa[c] = n
        fb = FontBuilder(U, isTTF=True); fb.setupGlyphOrder(list(glifos)); fb.setupCharacterMap(mapa); fb.setupGlyf(glifos)
        fb.setupHorizontalMetrics({k: (U, fb.font['glyf'][k].xMin if fb.font['glyf'][k].numberOfContours else 0) for k in glifos}); fb.setupHorizontalHeader(ascent=896, descent=-128)
        nom = f'Vantel apps {id_}'
        fb.setupNameTable({'familyName': nom, 'styleName': 'Regular', 'uniqueFontIdentifier': nom + ' 1', 'fullName': nom, 'psName': nom.replace(' ', '') + '-Regular', 'version': 'Version 1.000', 'copyright': 'Capataz / Vantel. Contiene simbolos del estilo original, con su licencia.'})
        fb.setupOS2(sTypoAscender=896, sTypoDescender=-128, usWinAscent=896, usWinDescent=128); fb.setupPost(); fb.font['head'].created = fb.font['head'].modified = 0; fb.font.recalcTimestamp = False
        fb.save(sale / f'{id_}.ttf'); total += (sale / f'{id_}.ttf').stat().st_size
    print(len(cps), 'simbolos,', len(est), 'estilos,', total // 1024, 'KB')
    if len(sys.argv) > 1:
        from PIL import ImageDraw, ImageFont
        k = 40; o = Image.new('L', (len(cps) // 2 * k + k, len(est) * 2 * k + 10), 255); d = ImageDraw.Draw(o)
        for j, id_ in enumerate(est):
            ft = ImageFont.truetype(str(sale / f'{id_}.ttf'), 26); m = (len(cps) + 1) // 2
            for i, c in enumerate(cps): d.text((i % m * k + 7, (j * 2 + i // m) * k + 7), chr(c), font=ft, fill=0)
        o.save(sys.argv[1])

if __name__ == '__main__': main()

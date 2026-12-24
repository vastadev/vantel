"""Dibuja la familia de iconos «Vantel Mapple» y arma assets/iconos/mapple.ttf.

Todos los dibujos son propios: se describen aqui con figuras simples en una hoja de 100 x 100. Cada uno
se pinta en grande, se le saca el contorno y ese contorno va a la fuente.

    python tools/iconos_mapple.py [lamina.png]     (necesita Pillow y fontTools)
"""
import math, re, sys
from pathlib import Path
from PIL import Image, ImageDraw
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

RAIZ = Path(__file__).resolve().parent.parent
G = 512          # grilla donde se saca el contorno
E = 4            # se pinta 4 veces mas grande y se promedia
K = G * E / 100

class H:
    """Hoja de dibujo. `v=1` pinta y `v=0` cala."""
    def __init__(s): s.i = Image.new('L', (G * E, G * E), 0); s.d = ImageDraw.Draw(s.i)
    def c(s, x, y, r, v=1): s.d.ellipse([(x - r) * K, (y - r) * K, (x + r) * K, (y + r) * K], fill=255 * v)
    def el(s, x0, y0, x1, y1, v=1): s.d.ellipse([x0 * K, y0 * K, x1 * K, y1 * K], fill=255 * v)
    def rr(s, x0, y0, x1, y1, r, v=1): s.d.rounded_rectangle([x0 * K, y0 * K, x1 * K, y1 * K], radius=r * K, fill=255 * v)
    def l(s, pts, w=8, v=1):
        p = [(x * K, y * K) for x, y in pts]
        for a, b in zip(p, p[1:]):
            n = math.hypot(b[0] - a[0], b[1] - a[1]) or 1
            dx, dy = -(b[1] - a[1]) / n * w * K / 2, (b[0] - a[0]) / n * w * K / 2
            s.d.polygon([(a[0] + dx, a[1] + dy), (b[0] + dx, b[1] + dy), (b[0] - dx, b[1] - dy), (a[0] - dx, a[1] - dy)], fill=255 * v)
        for x, y in pts: s.c(x, y, w / 2, v)
    def arco(s, x, y, r, a0, a1, w=8, v=1, ry=None):
        n = max(8, int(abs(a1 - a0) / 3)); ry = ry or r
        s.l([(x + r * math.cos(math.radians(a0 + (a1 - a0) * t / n)), y + ry * math.sin(math.radians(a0 + (a1 - a0) * t / n))) for t in range(n + 1)], w, v)
    def p(s, pts, r=0, v=1):
        s.d.polygon([(x * K, y * K) for x, y in pts], fill=255 * v)
        if r: s.l(list(pts) + [pts[0]], 2 * r, v)
    def b(s, ini, *cs, r=0, v=1, w=0):
        """Curvas de Bezier: cada una (c1, c2, fin). Rellena, o traza con `w`."""
        q = [ini]
        for a, b, f in cs:
            o = q[-1]
            for t in range(1, 25):
                t /= 24; m = 1 - t
                q.append(tuple(m**3 * o[k] + 3 * m * m * t * a[k] + 3 * m * t * t * b[k] + t**3 * f[k] for k in (0, 1)))
        s.l(q, w, v) if w else s.p(q, r, v)

I = {}
def icono(f): I[f.__name__.rstrip('_')] = f; return f

def nube(h, x=0, y=0, k=1.0, v=1, m=0):
    """Nube con la base recta; `m` la agranda (para calarla alrededor)."""
    t = lambda a, b: (x + a * k, y + b * k)
    for a, b, r in [(32, 58, 18), (52, 42, 24), (72, 59, 17)]: h.c(*t(a, b), r * k + m, v)
    (x0, y0), (x1, y1) = t(32, 50), t(72, 76)
    h.rr(x0 - m, y0 - m, x1 + m, y1 + m, 1, v)
def tachado(h):
    h.l([(16, 14), (86, 86)], 19, 0); h.l([(16, 14), (86, 86)], 7.5)
def bocina(h, x=0):
    h.p([(12 + x, 40), (26 + x, 40), (44 + x, 25), (44 + x, 75), (26 + x, 60), (12 + x, 60)], 4)
def pila(h, n):
    h.rr(6, 28, 84, 72, 13); h.rr(13, 35, 77, 65, 7, 0); h.rr(88, 42, 94, 58, 3)
    if n: h.rr(18, 40, 18 + 54 * n, 60, 3.5)
def reloj_(h, x=50, y=50, r=40):
    h.c(x, y, r); h.l([(x, y - r * 0.58), (x, y), (x + r * 0.38, y + r * 0.24)], 7.5, 0)
def hojita(h):
    h.b((22, 8), ((22, 8), (58, 8), (58, 8)), ((58, 8), (80, 30), (80, 30)), ((80, 30), (80, 92), (80, 92)), ((80, 92), (22, 92), (22, 92)), r=0)

@icono
def cpu(h):
    for p in (36, 50, 64):
        h.l([(p, 11), (p, 89)], 5.5); h.l([(11, p), (89, p)], 5.5)
    h.rr(18, 18, 82, 82, 13, 0); h.rr(21, 21, 79, 79, 12); h.rr(34, 34, 66, 66, 6, 0); h.rr(40, 40, 60, 60, 3.5)
@icono
def chip(h):
    for p in (28, 42.6, 57.3, 72): h.l([(p, 18), (p, 82)], 6)
    h.rr(9, 27, 91, 73, 11, 0); h.rr(11, 30, 89, 70, 10); h.c(25, 50, 5, 0)
@icono
def gpu(h):
    h.l([(9, 20), (9, 84)], 7); h.rr(9, 27, 93, 69, 9); h.rr(26, 66, 62, 79, 3)
    for x in (37, 69):
        h.c(x, 48, 14.5, 0); h.c(x, 48, 4)
        for a in range(4): h.arco(x + 6 * math.cos(a * math.pi / 2), 48 + 6 * math.sin(a * math.pi / 2), 4, a * 90 - 100, a * 90 + 20, 3.6)
@icono
def ram(h):
    h.rr(6, 28, 94, 66, 8); h.c(6, 47, 5, 0); h.c(94, 47, 5, 0)
    for x in (20, 43, 66): h.rr(x, 37, x + 14, 54, 2.5, 0)
    for x in range(16, 88, 11): h.rr(x, 66, x + 6, 76, 2)
@icono
def disco(h):
    h.p([(26, 24), (74, 24), (88, 56), (12, 56)], 5); h.rr(6, 50, 94, 57, 0, 0); h.rr(7, 55, 93, 80, 9)
    h.c(80, 67.5, 4.2, 0); h.l([(20, 67.5), (46, 67.5)], 5, 0)
@icono
def base_datos(h):
    h.rr(16, 24, 84, 76, 0); h.el(16, 62, 84, 92); h.el(16, 8, 84, 40)
    for y in (24, 43, 61): h.arco(50, y, 37, 0, 180, 5, 0, ry=15)
    h.d.rectangle([0, 0, 15.6 * K, 100 * K], fill=0); h.d.rectangle([84.4 * K, 0, 100 * K, 100 * K], fill=0)
@icono
def rayo(h): h.p([(57, 10), (22, 55), (46, 55), (41, 90), (78, 43), (54, 43)], 4)
@icono
def hoja(h):
    h.b((22, 78), ((2, 34), (38, 14), (88, 12)), ((92, 60), (66, 96), (22, 78)), r=2); h.b((12, 92), ((24, 66), (42, 50), (64, 40)), w=6, v=0); h.b((10, 94), ((16, 82), (20, 76), (24, 71)), w=7)
@icono
def cohete(h):
    h.b((86, 14), ((60, 12), (42, 24), (30, 46)), ((30, 46), (54, 70), (54, 70)), ((76, 58), (88, 40), (86, 14)), r=3)
    h.p([(32, 40), (14, 46), (22, 58)], 3); h.p([(60, 68), (54, 86), (42, 78)], 3); h.c(63, 37, 8, 0)
    h.b((26, 66), ((14, 70), (14, 80), (13, 87)), ((20, 86), (30, 86), (34, 74)), r=2)
@icono
def velocimetro(h):
    h.c(50, 52, 41); h.d.pieslice([9 * K, 11 * K, 91 * K, 93 * K], 50, 130, fill=0); h.c(50, 58, 14, 0); h.l([(50, 58), (68, 33)], 13, 0); h.l([(50, 58), (68, 33)], 6.5); h.c(50, 58, 8.5)
    for a in (180, 225, 270): h.c(50 + 30 * math.cos(math.radians(a)), 52 + 30 * math.sin(math.radians(a)), 3.8, 0)
@icono
def bateria(h): pila(h, 0.75)
@icono
def bateria_carga(h):
    pila(h, 1.0); q = [(50, 14), (26, 53), (43, 53), (38, 86), (64, 45), (47, 45)]; h.p(q, 8, 0); h.p(q, 2.5)
@icono
def enchufe(h):
    h.l([(35, 10), (35, 32)], 9); h.l([(65, 10), (65, 32)], 9); h.rr(18, 30, 82, 42, 5); h.d.pieslice([22 * K, 8 * K, 78 * K, 72 * K], 0, 180, fill=255); h.l([(50, 68), (50, 92)], 9)
@icono
def actividad(h): h.l([(8, 54), (26, 54), (39, 20), (58, 82), (71, 46), (76, 54), (92, 54)], 8.5)
@icono
def grafico(h):
    for x, y in ((10, 56), (32, 38), (54, 24), (76, 10)): h.rr(x, y, x + 15, 90, 5)
@icono
def termometro(h):
    h.rr(36, 6, 64, 74, 14); h.c(50, 73, 21); h.rr(43.5, 13, 56.5, 70, 6.5, 0); h.c(50, 73, 13.5, 0); h.l([(50, 36), (50, 70)], 6); h.c(50, 73, 8.8)
@icono
def ventilador(h):
    for a in range(3):
        t = math.radians(a * 120 - 90); u = lambda r, o: (50 + r * math.cos(t + o), 50 + r * math.sin(t + o))
        h.b(u(8, 0), (u(26, -0.75), u(46, -0.55), u(41, 0.05)), (u(40, 0.55), u(24, 0.75), u(8, 0.5)), r=2.5)
    h.c(50, 50, 12.5, 0); h.c(50, 50, 7.5)
@icono
def monitor(h): h.rr(7, 13, 93, 70, 10); h.rr(14.5, 20.5, 85.5, 56, 4, 0); h.rr(42, 70, 58, 84, 0); h.l([(33, 86), (67, 86)], 7)
@icono
def portatil(h): h.rr(16, 18, 84, 68, 9); h.rr(23, 25, 77, 61, 3.5, 0); h.rr(4, 71, 96, 81, 5); h.rr(41, 69, 59, 75, 2.5, 0)
@icono
def casa(h):
    h.p([(50, 13), (90, 48), (10, 48)], 4); h.rr(20, 40, 80, 88, 8); h.rr(41, 58, 59, 92, 5, 0)
@icono
def cuadricula(h):
    for x in (11, 53):
        for y in (11, 53): h.rr(x, y, x + 36, y + 36, 10)
@icono
def menu(h):
    for y in (27, 50, 73): h.l([(14, y), (86, y)], 8.5)
@icono
def ajustes(h):
    for a in range(8):
        t = math.radians(a * 45 + 22.5); u = lambda r, o: (50 + r * math.cos(t + o), 50 + r * math.sin(t + o))
        h.p([u(28, -0.30), u(41, -0.17), u(41, 0.17), u(28, 0.30)], 3)
    h.c(50, 50, 32); h.c(50, 50, 13.5, 0)
@icono
def deslizadores(h):
    for y, x in ((26, 66), (50, 34), (74, 58)):
        h.l([(12, y), (88, y)], 7); h.c(x, y, 14, 0); h.c(x, y, 9.5)
@icono
def reloj(h): reloj_(h)
@icono
def calendario(h):
    h.rr(11, 16, 89, 89, 14); h.rr(18.5, 38, 81.5, 81.5, 7, 0)
    for x in (30, 70): h.l([(x, 10), (x, 20)], 14, 0); h.l([(x, 11), (x, 21)], 7.5)
    for y in (50, 67):
        for x in (32, 50, 68): h.rr(x - 5, y - 5, x + 5, y + 5, 2.6)
@icono
def portapapeles(h):
    h.rr(17, 14, 83, 93, 13); h.rr(29, 3, 71, 27, 9, 0); h.rr(33, 7, 67, 23, 7)
    for y, x in ((43, 68), (58, 68), (73, 54)): h.l([(33, y), (x, y)], 6, 0)
@icono
def bombilla(h):
    h.c(50, 38, 31); h.p([(28, 56), (72, 56), (63, 71), (37, 71)], 3); h.l([(38, 81), (62, 81)], 6.5); h.l([(44, 91), (56, 91)], 6.5); h.b((36, 38), ((36, 29), (42, 24), (50, 24)), w=5, v=0)
def _wifi(h):
    for r in (62, 41): h.arco(50, 80, r, 226, 314, 10.5)
    h.p([(50, 85), (35, 65), (43, 60), (50, 59), (57, 60), (65, 65)], 2.5)
@icono
def wifi(h): _wifi(h)
@icono
def bluetooth(h): h.l([(28, 30), (70, 68), (50, 90), (50, 10), (70, 32), (28, 70)], 8)
@icono
def volumen(h):
    bocina(h)
    for r in (18, 33): h.arco(44, 50, r, -42, 42, 7.5)
@icono
def microfono(h): h.rr(35, 6, 65, 60, 15); h.arco(50, 46, 28, 0, 180, 7.5); h.l([(50, 74), (50, 90)], 7.5); h.l([(34, 91), (66, 91)], 7)
@icono
def campana(h):
    h.b((14, 71), ((26, 60), (22, 48), (24, 36)), ((26, 18), (38, 11), (50, 11)), ((62, 11), (74, 18), (76, 36)), ((78, 48), (74, 60), (86, 71)), r=4); h.d.pieslice([37 * K, 68 * K, 63 * K, 94 * K], 0, 180, fill=255); h.rr(30, 75, 70, 80.5, 0, 0)
@icono
def musica(h):
    h.el(12, 64, 42, 90); h.el(58, 54, 88, 80); h.l([(38, 76), (38, 24)], 8); h.l([(84, 66), (84, 14)], 8); h.p([(36, 20), (86, 10), (86, 26), (36, 36)], 2)
@icono
def nube_(h): nube(h, 0, 2)
@icono
def sol(h):
    h.c(50, 50, 20)
    for a in range(8):
        t = math.radians(a * 45); h.l([(50 + 32 * math.cos(t), 50 + 32 * math.sin(t)), (50 + 41 * math.cos(t), 50 + 41 * math.sin(t))], 7.5)
@icono
def luna(h): h.c(47, 53, 38); h.c(65, 36, 33, 0)
@icono
def nota(h):
    h.rr(10, 16, 82, 88, 14); h.l([(46, 56), (86, 16)], 25, 0); h.rr(17.5, 23.5, 74.5, 80.5, 7, 0); h.l([(48, 54), (82, 20)], 11); h.p([(38, 64), (42, 50), (52, 60)], 1.5)
@icono
def usb(h):
    h.l([(50, 16), (50, 82)], 6.5); h.p([(50, 6), (59, 21), (41, 21)], 2); h.c(50, 85, 9); h.l([(50, 68), (28, 54), (28, 42)], 6.5); h.c(28, 40, 7.5); h.l([(50, 57), (72, 43), (72, 32)], 6.5); h.rr(65, 22, 79, 36, 2)
@icono
def apagar(h): h.arco(50, 54, 34, -52, 232, 8.5); h.l([(50, 11), (50, 46)], 8.5)
@icono
def chevron_abajo(h): h.l([(20, 37), (50, 66), (80, 37)], 9.5)
@icono
def chevron_arriba(h): h.l([(20, 64), (50, 35), (80, 64)], 9.5)
@icono
def chevron_izq(h): h.l([(64, 20), (35, 50), (64, 80)], 9.5)
@icono
def estrella(h): h.p([(50 + r * math.cos(math.radians(-90 + 36 * i)), 53 + r * math.sin(math.radians(-90 + 36 * i))) for i in range(10) for r in [39 if i % 2 == 0 else 17.5]], 4)
@icono
def corazon(h): h.b((50, 88), ((20, 68), (8, 50), (8, 34)), ((8, 10), (40, 6), (50, 27)), ((60, 6), (92, 10), (92, 34)), ((92, 50), (80, 68), (50, 88)), r=2)
@icono
def bateria_vacia(h): pila(h, 0)
@icono
def bateria_baja(h): pila(h, 0.25)
@icono
def bateria_media(h): pila(h, 0.52)
@icono
def bateria_llena(h): pila(h, 1.0)
@icono
def teclado(h):
    h.rr(5, 22, 95, 78, 12)
    for f, y in enumerate((36, 50)):
        for i in range(6): h.rr(15.5 + i * 12, y - 4, 23.5 + i * 12, y + 4, 2.2, 0)
    h.l([(32, 65), (68, 65)], 6.5, 0); h.c(19.5, 65, 3.6, 0); h.c(80.5, 65, 3.6, 0)
@icono
def bajada(h): h.l([(50, 14), (50, 84)], 9); h.l([(22, 57), (50, 85), (78, 57)], 9)
@icono
def subida(h): h.l([(50, 86), (50, 16)], 9); h.l([(22, 43), (50, 15), (78, 43)], 9)
@icono
def lluvia(h):
    nube(h, 0, -14, 1)
    for x in (30, 50, 70): h.l([(x + 2, 74), (x - 4, 90)], 7)
@icono
def tormenta(h):
    nube(h, 0, -14, 1); q = [(56, 50), (38, 76), (50, 76), (44, 95), (66, 68), (54, 68), (60, 50)]; h.p(q, 6, 0); h.p(q, 1.6)
@icono
def nieve(h):
    nube(h, 0, -14, 1)
    for x, y in ((30, 75), (50, 81), (70, 75), (38, 91), (62, 91)): h.c(x, y, 4.6)
@icono
def niebla(h):
    nube(h, 0, -16, 1); h.l([(16, 74), (74, 74)], 7); h.l([(28, 88), (84, 88)], 7)
@icono
def nube_sol(h):
    h.c(66, 34, 15)
    for a in range(-150, 40, 45):
        t = math.radians(a); h.l([(66 + 23 * math.cos(t), 34 + 23 * math.sin(t)), (66 + 29 * math.cos(t), 34 + 29 * math.sin(t))], 6)
    nube(h, 0, 26, 0.82, 0, 6); nube(h, 0, 26, 0.82)
@icono
def wifi_off(h): _wifi(h); tachado(h)
@icono
def volumen_mute(h): bocina(h); h.l([(60, 37), (86, 63)], 8); h.l([(86, 37), (60, 63)], 8)
@icono
def microfono_mute(h): microfono(h); tachado(h)
@icono
def reloj_arena(h):
    h.l([(24, 11), (76, 11)], 8); h.l([(24, 89), (76, 89)], 8); h.b((28, 14), ((28, 38), (44, 42), (44, 50)), ((44, 58), (28, 62), (28, 86)), ((28, 86), (72, 86), (72, 86)), ((72, 62), (56, 58), (56, 50)), ((56, 42), (72, 38), (72, 14)))
    h.b((36, 20), ((37, 32), (44, 36), (50, 42)), ((56, 36), (63, 32), (64, 20)), r=0.5, v=0); h.b((37, 80), ((40, 70), (45, 68), (50, 66)), ((55, 68), (60, 70), (63, 80)), r=0.5, v=0)
@icono
def alarma(h):
    h.l([(12, 26), (28, 12)], 9); h.l([(88, 26), (72, 12)], 9); h.l([(24, 80), (17, 89)], 7.5); h.l([(76, 80), (83, 89)], 7.5); h.c(50, 53, 38, 0); reloj_(h, 50, 53, 34)
@icono
def cronometro(h): h.l([(41, 7), (59, 7)], 8); h.l([(50, 7), (50, 20)], 8); h.l([(80, 24), (86, 30)], 8); h.c(50, 56, 40, 0); h.c(50, 56, 36); h.l([(50, 56), (64, 39)], 7.5, 0); h.c(50, 56, 5, 0)
@icono
def red(h):
    h.c(50, 50, 40); h.d.ellipse([32 * K, 10 * K, 68 * K, 90 * K], fill=0); h.d.ellipse([37.5 * K, 10 * K, 62.5 * K, 90 * K], fill=255); h.l([(50, 6), (50, 94)], 5.5, 0); h.l([(6, 37), (94, 37)], 5.5, 0); h.l([(6, 63), (94, 63)], 5.5, 0)
@icono
def ethernet(h):
    h.rr(37, 8, 63, 32, 6); h.rr(8, 68, 34, 92, 6); h.rr(66, 68, 92, 92, 6); h.l([(50, 30), (50, 50)], 7); h.l([(21, 68), (21, 50), (79, 50), (79, 68)], 7)
@icono
def camara(h): h.p([(38, 17), (62, 17), (70, 32), (30, 32)], 4); h.rr(6, 26, 94, 84, 14); h.c(50, 55, 21, 0); h.c(50, 55, 14.5); h.c(80, 39, 3.8, 0)
@icono
def play(h): h.p([(27, 17), (82, 50), (27, 83)], 7)
@icono
def pausa(h): h.rr(22, 14, 42, 86, 6.5); h.rr(58, 14, 78, 86, 6.5)
@icono
def siguiente(h): h.p([(12, 25), (44, 50), (12, 75)], 5); h.p([(46, 25), (78, 50), (46, 75)], 5); h.rr(82, 20, 91, 80, 4)
@icono
def anterior(h): h.p([(88, 25), (56, 50), (88, 75)], 5); h.p([(54, 25), (22, 50), (54, 75)], 5); h.rr(9, 20, 18, 80, 4)
@icono
def brillo(h):
    h.c(50, 50, 21)
    for a in range(8):
        t = math.radians(a * 45); h.c(50 + 36 * math.cos(t), 50 + 36 * math.sin(t), 5.2)
@icono
def ventana(h):
    h.rr(7, 14, 93, 86, 13); h.rr(14.5, 34, 85.5, 78.5, 6, 0)
    for x in (19, 30, 41): h.c(x, 24.5, 3.6, 0)
@icono
def ondas(h):
    for x, a in ((12, 10), (27, 24), (42, 38), (57, 20), (72, 30), (87, 12)): h.l([(x, 50 - a), (x, 50 + a)], 7.5)
@icono
def carpeta(h): h.rr(6, 18, 48, 50, 9); h.p([(40, 21), (52, 31), (40, 31)], 3); h.rr(6, 28, 94, 84, 11); h.l([(6, 42), (94, 42)], 4.5, 0)
def _doc(h):
    h.rr(18, 6, 82, 94, 12); h.p([(55, 0), (100, 0), (100, 36)], 0, 0); h.p([(59, 11), (59, 31), (79, 31)], 2.6)
@icono
def documento(h):
    _doc(h)
    for y, x in ((50, 67), (64, 67), (78, 52)): h.l([(33, y), (x, y)], 5.8, 0)
@icono
def imagen(h): h.rr(7, 15, 93, 85, 14); h.c(31, 37, 7.5, 0); h.p([(16, 76), (38, 54), (50, 65), (68, 44), (84, 62), (84, 76)], 1.5, 0)
@icono
def video(h): h.rr(5, 24, 66, 76, 13); h.p([(76, 44), (92, 32), (92, 68), (76, 56)], 3.5)
@icono
def terminal(h): h.rr(7, 14, 93, 86, 14); h.l([(25, 35), (41, 50), (25, 65)], 7.5, 0); h.l([(51, 66), (73, 66)], 7.5, 0)
@icono
def reiniciar(h): h.arco(50, 52, 34, -28, 250, 8.5); h.p([(89, 20), (87, 44), (66, 32)], 3)
@icono
def candado(h): h.arco(50, 34, 19, 180, 360, 8.5); h.l([(31, 34), (31, 50)], 8.5); h.l([(69, 34), (69, 50)], 8.5); h.rr(17, 44, 83, 92, 12); h.c(50, 63, 6, 0); h.l([(50, 64), (50, 75)], 5.5, 0)
@icono
def salir(h): h.rr(10, 12, 58, 88, 12); h.rr(17.5, 19.5, 50.5, 80.5, 5, 0); h.l([(34, 50), (90, 50)], 20, 0); h.l([(36, 50), (88, 50)], 8); h.l([(71, 33), (89, 50), (71, 67)], 8)
@icono
def tareas(h):
    for y in (24, 50, 76): h.l([(44, y), (90, y)], 8)
    for y in (24, 50): h.l([(9, y), (17, y + 8), (31, y - 9)], 7)
    h.c(20, 76, 7.5)
@icono
def campana_alarma(h):
    campana(h); o = h.i.resize((int(G * E * .78),) * 2); h.i.paste(0, (0, 0, G * E, G * E)); h.i.paste(o, (int(G * E * .11), int(G * E * .13)))
    h.arco(50, 48, 44, 150, 210, 7); h.arco(50, 48, 44, -30, 30, 7)
@icono
def tomate(h): h.el(10, 24, 90, 92); h.p([(50, 27), (26, 18), (40, 34), (50, 46), (60, 34), (74, 18)], 6, 0); h.p([(50, 27), (28, 19), (42, 33), (50, 41), (58, 33), (72, 19)], 2); h.l([(50, 24), (54, 8)], 7)
@icono
def mas(h): h.l([(50, 14), (50, 86)], 9.5); h.l([(14, 50), (86, 50)], 9.5)
@icono
def basura(h):
    h.l([(14, 23), (86, 23)], 8); h.rr(36, 8, 64, 24, 7); h.rr(43, 14.5, 57, 20, 2, 0); h.p([(25, 34), (75, 34), (70, 88), (30, 88)], 5)
    for x, k in ((38, 1.5), (50, 0), (62, -1.5)): h.l([(x, 46), (x + k, 77)], 5, 0)
@icono
def detener(h): h.rr(17, 17, 83, 83, 13)
@icono
def circulo(h): h.c(50, 50, 40)

# ------------------------------------------------------------------------------------- contornos

def contornos(img):
    """Marching squares con interpolacion sobre la grilla suavizada."""
    im = img.resize((G, G), Image.BOX); px = im.tobytes(); caja = im.getbbox()
    if not caja: return []
    v = lambda x, y: px[y * G + x] if 0 <= x < G and 0 <= y < G else 0
    sig = {}
    x0, y0, x1, y1 = caja
    for y in range(y0 - 1, y1):
        for x in range(x0 - 1, x1):
            a, b, c, d = v(x, y), v(x + 1, y), v(x + 1, y + 1), v(x, y + 1)
            k = (a > 127) | (b > 127) << 1 | (c > 127) << 2 | (d > 127) << 3
            if k in (0, 15): continue
            f = lambda p, q: (127.5 - p) / (q - p)
            ar, de, ab, iz = ('h', x, y), ('v', x + 1, y), ('h', x, y + 1), ('v', x, y)
            pos = {ar: lambda: (x + f(a, b), y), de: lambda: (x + 1, y + f(b, c)), ab: lambda: (x + f(d, c), y + 1), iz: lambda: (x, y + f(a, d))}
            # El relleno queda siempre a la derecha del recorrido.
            seg = {1: [(iz, ar)], 2: [(ar, de)], 4: [(de, ab)], 8: [(ab, iz)], 3: [(iz, de)], 6: [(ar, ab)], 12: [(de, iz)], 9: [(ab, ar)], 7: [(iz, ab)], 14: [(ar, iz)], 13: [(de, ar)], 11: [(ab, de)], 5: [(iz, ar), (de, ab)], 10: [(ar, de), (ab, iz)]}[k]
            for p, q in seg: sig[p] = (q, pos[p]())
    res = []
    while sig:
        ini, (q, pt) = sig.popitem(); c = [pt]
        while q != ini: q, pt = sig.pop(q); c.append(pt)
        res.append(c)
    return res

def simplificar(c, tol=0.22):
    def dp(a):
        if len(a) < 3: return a
        (x0, y0), (x1, y1) = a[0], a[-1]; n = math.hypot(x1 - x0, y1 - y0) or 1e-9
        m, k = max((abs((x1 - x0) * (y0 - y) - (x0 - x) * (y1 - y0)) / n, i) for i, (x, y) in enumerate(a))
        return dp(a[:k + 1])[:-1] + dp(a[k:]) if m > tol else [a[0], a[-1]]
    far = max(range(len(c)), key=lambda i: (c[i][0] - c[0][0]) ** 2 + (c[i][1] - c[0][1]) ** 2)
    return dp(c[:far + 1])[:-1] + dp(c[far:] + [c[0]])[:-1]

def main():
    rs = (RAIZ / 'src/iconos.rs').read_text(encoding='utf-8')
    claves = re.findall(r'^    \("(\w+)", "[^"]*"\),', rs[rs.index('CLAVES'):rs.index('pub const ESTILOS')], re.M)
    faltan = [k for k in claves if k not in I]
    assert not faltan and len(claves) == 88, faltan
    U = 1024; esc = U / G; glifos = {'.notdef': TTGlyphPen(None).glyph()}; hojas = []
    for k in claves:
        h = H(); I[k](h); hojas.append(h.i); pen = TTGlyphPen(None)
        for c in contornos(h.i):
            c = simplificar(c)
            if len(c) < 3: continue
            p = [(round(x * esc), round((G - y) * esc) - 128) for x, y in c]
            pen.moveTo(p[0]); [pen.lineTo(q) for q in p[1:]]; pen.closePath()
        glifos[k] = pen.glyph()
    fb = FontBuilder(U, isTTF=True); fb.setupGlyphOrder(['.notdef'] + claves); fb.setupCharacterMap({0xE000 + i: k for i, k in enumerate(claves)}); fb.setupGlyf(glifos)
    fb.setupHorizontalMetrics({k: (U, fb.font['glyf'][k].xMin if fb.font['glyf'][k].numberOfContours else 0) for k in glifos}); fb.setupHorizontalHeader(ascent=896, descent=-128)
    fb.setupNameTable({'familyName': 'Vantel mapple', 'styleName': 'Regular', 'uniqueFontIdentifier': 'Vantel mapple 1', 'fullName': 'Vantel mapple', 'psName': 'VantelMapple-Regular', 'version': 'Version 1.000', 'copyright': 'Capataz / Vantel. Dibujos propios.'})
    fb.setupOS2(sTypoAscender=896, sTypoDescender=-128, usWinAscent=896, usWinDescent=128); fb.setupPost()
    fb.font['head'].created = fb.font['head'].modified = 0; fb.font.recalcTimestamp = False
    sale = RAIZ / 'assets/iconos/mapple.ttf'; fb.save(sale); print(sale, sale.stat().st_size, 'bytes')
    if len(sys.argv) > 1:
        o = Image.new('L', (11 * 110, 8 * 110), 255)
        for i, im in enumerate(hojas): o.paste(0, (i % 11 * 110 + 15, i // 11 * 110 + 15), im.resize((80, 80), Image.LANCZOS))
        o.save(sys.argv[1])

if __name__ == '__main__': main()

"""Genera los íconos de las apps de Vantel (estilo minimalista: fondo de color plano,
símbolo negro de trazo redondeado). Salidas: png/ (48, 96, 256, 1024), ico/, rgba/ (96).

Uso:  python assets/logo/apps/generar_iconos.py
"""
import math
from pathlib import Path
from PIL import Image, ImageDraw

AQUI = Path(__file__).parent
SS = 4                      # supermuestreo
N = 1024 * SS
TINTA = (12, 12, 12, 255)
TRAZO = 50                  # grosor en espacio 1024


def s(v):
    return v * SS


def redondear(pts, r, cerrado=True, pasos=12):
    """Polígono con esquinas redondeadas de radio r (lista de puntos muestreados)."""
    out = []
    n = len(pts)
    rango = range(n) if cerrado else range(1, n - 1)
    if not cerrado:
        out.append(pts[0])
    for i in rango:
        p0, p1, p2 = pts[i - 1], pts[i], pts[(i + 1) % n]
        v1 = (p0[0] - p1[0], p0[1] - p1[1]); v2 = (p2[0] - p1[0], p2[1] - p1[1])
        l1 = math.hypot(*v1); l2 = math.hypot(*v2)
        rr = min(r, l1 / 2, l2 / 2)
        a = (p1[0] + v1[0] / l1 * rr, p1[1] + v1[1] / l1 * rr)
        b = (p1[0] + v2[0] / l2 * rr, p1[1] + v2[1] / l2 * rr)
        for k in range(pasos + 1):  # Bézier cuadrática a→p1→b
            t = k / pasos
            out.append(((1 - t) ** 2 * a[0] + 2 * (1 - t) * t * p1[0] + t * t * b[0],
                        (1 - t) ** 2 * a[1] + 2 * (1 - t) * t * p1[1] + t * t * b[1]))
    if not cerrado:
        out.append(pts[-1])
    elif out:
        out.append(out[0])
    return out


class Lienzo:
    def __init__(self, fondo):
        self.im = Image.new("RGBA", (N, N), (0, 0, 0, 0))
        self.d = ImageDraw.Draw(self.im)
        self.fondo = fondo
        self.d.rounded_rectangle((0, 0, N - 1, N - 1), radius=s(230), fill=fondo)

    def trazo(self, pts, w=TRAZO, color=TINTA):
        P = [(s(x), s(y)) for x, y in pts]
        self.d.line(P, fill=color, width=s(w), joint="curve")
        for x, y in (P[0], P[-1]):
            rr = s(w) / 2
            self.d.ellipse((x - rr, y - rr, x + rr, y + rr), fill=color)

    def relleno(self, pts, color=TINTA):
        self.d.polygon([(s(x), s(y)) for x, y in pts], fill=color)

    def rrect(self, caja, r, fill=None, w=None, color=TINTA):
        c = tuple(s(v) for v in caja)
        if fill is not None:
            self.d.rounded_rectangle(c, radius=s(r), fill=fill)
        else:
            self.d.rounded_rectangle(c, radius=s(r), outline=color, width=s(w or TRAZO))

    def circulo(self, cx, cy, r, w=TRAZO, fill=None):
        c = (s(cx - r), s(cy - r), s(cx + r), s(cy + r))
        if fill is not None:
            self.d.ellipse(c, fill=fill)
        else:
            self.d.ellipse(c, outline=TINTA, width=s(w))

    def guardar(self, nombre):
        im = self.im.resize((1024, 1024), Image.LANCZOS)
        (AQUI / "png").mkdir(exist_ok=True); (AQUI / "ico").mkdir(exist_ok=True); (AQUI / "rgba").mkdir(exist_ok=True)
        for t in (1024, 256, 96, 48):
            im.resize((t, t), Image.LANCZOS).save(AQUI / "png" / f"vantel-{nombre}-{t}.png")
        im.save(AQUI / "ico" / f"vantel-{nombre}.ico",
                sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
        (AQUI / "rgba" / f"vantel-{nombre}-96.rgba").write_bytes(im.resize((96, 96), Image.LANCZOS).tobytes())


def pagina(L, x0=318, y0=250, x1=706, y1=774, pliegue=120):
    L.trazo(redondear([(x0, y0), (x1 - pliegue, y0), (x1, y0 + pliegue), (x1, y1), (x0, y1)], 46))
    L.trazo(redondear([(x1 - pliegue, y0), (x1 - pliegue, y0 + pliegue), (x1, y0 + pliegue)], 30, cerrado=False))


def explorador():
    L = Lienzo((255, 208, 46, 255))
    # pestaña y panel trasero
    L.rrect((236, 268, 486, 420), 44, fill=TINTA)
    L.rrect((236, 330, 788, 520), 44, fill=TINTA)
    # separación y panel frontal
    L.rrect((210, 400, 814, 800), 64, fill=L.fondo)
    L.rrect((236, 428, 788, 760), 52, fill=TINTA)
    L.guardar("explorador")


def notas():
    L = Lienzo((247, 235, 211, 255))
    pagina(L)
    L.trazo([(420, 520), (604, 520)])
    L.trazo([(420, 628), (604, 628)])
    L.guardar("notas")


def pdf():
    L = Lienzo((255, 122, 34, 255))
    pagina(L, x0=300, x1=672, y1=764)
    # hueco alrededor de la lupa
    L.circulo(640, 650, 150, fill=L.fondo)
    L.relleno([(700, 760), (800, 860), (860, 800), (760, 700)], color=L.fondo)
    L.circulo(640, 650, 92)
    L.trazo([(708, 718), (782, 792)])
    L.guardar("pdf")


def tareas():
    L = Lienzo((255, 102, 153, 255))
    L.trazo(redondear([(306, 300), (718, 300), (718, 780), (306, 780)], 56))
    L.rrect((402, 236, 622, 352), 34, fill=L.fondo)
    L.rrect((424, 248, 600, 340), 28, w=TRAZO)
    L.trazo([(416, 560), (488, 632), (612, 498)])
    L.guardar("tareas")


def desinstalador():
    L = Lienzo((155, 123, 255, 255))
    L.trazo([(252, 340), (772, 340)])
    L.trazo(redondear([(432, 340), (432, 262), (592, 262), (592, 340)], 30, cerrado=False))
    L.trazo(redondear([(310, 340), (350, 776), (674, 776), (714, 340)], 52, cerrado=False))
    for x in (444, 512, 580):
        L.trazo([(x, 460), (x, 660)])
    L.guardar("desinstalador")


def ajustes():
    L = Lienzo((46, 222, 128, 255))
    cx, cy, dientes = 512, 512, 8
    pts = []
    paso = 2 * math.pi / dientes
    for i in range(dientes):
        c = i * paso - math.pi / 2
        for da, r in ((-0.30, 212), (-0.17, 292), (0.17, 292), (0.30, 212)):
            pts.append((cx + r * math.cos(c + da * paso / 0.785), cy + r * math.sin(c + da * paso / 0.785)))
    L.trazo(redondear(pts, 18, pasos=6))
    L.circulo(cx, cy, 92)
    L.guardar("ajustes")


def arco(cx, cy, r, a0, a1, pasos=60):
    """Puntos de un arco (grados, sentido horario en pantalla)."""
    return [(cx + r * math.cos(math.radians(a0 + (a1 - a0) * k / pasos)),
             cy + r * math.sin(math.radians(a0 + (a1 - a0) * k / pasos))) for k in range(pasos + 1)]


def punta(L, x, y, ang, largo=96):
    """Punta de flecha en (x, y) apuntando hacia el angulo `ang` (grados)."""
    for d in (150, -150):
        a = math.radians(ang + d)
        L.trazo([(x + largo * math.cos(a), y + largo * math.sin(a)), (x, y)])


def actualizador():
    L = Lienzo((64, 196, 255, 255))
    # Dos flechas en circulo (sincronizar) y una flecha hacia arriba al centro: "version nueva".
    cx, cy, r = 512, 512, 268
    for a0 in (-150, 30):
        a1 = a0 + 120
        L.trazo(arco(cx, cy, r, a0, a1))
        x, y = cx + r * math.cos(math.radians(a1)), cy + r * math.sin(math.radians(a1))
        punta(L, x, y, a1 + 90)
    L.trazo([(512, 618), (512, 410)])
    L.trazo([(430, 486), (512, 404), (594, 486)])
    L.guardar("actualizador")


def descargas():
    L = Lienzo((92, 148, 255, 255))
    L.trazo([(512, 250), (512, 590)], w=60)
    L.trazo([(380, 462), (512, 594), (644, 462)], w=60)
    L.trazo(redondear([(270, 620), (270, 774), (754, 774), (754, 620)], 56, cerrado=False), w=60)
    L.guardar("descargas")


def video():
    L = Lienzo((255, 99, 99, 255))
    L.rrect((232, 292, 792, 732), 92, w=60)
    L.relleno(redondear([(448, 408), (448, 616), (626, 512)], 26))
    L.guardar("video")


def elipse(cx, cy, a, b, giro, pasos=90):
    """Puntos de una elipse inclinada (grados)."""
    g = math.radians(giro)
    return [(cx + a * math.cos(t) * math.cos(g) - b * math.sin(t) * math.sin(g),
             cy + a * math.cos(t) * math.sin(g) + b * math.sin(t) * math.cos(g))
            for t in (2 * math.pi * k / pasos for k in range(pasos))]


def musica():
    # Dos corcheas: cabezas llenas e inclinadas, plicas finas y una barra gruesa que las une.
    L = Lienzo((190, 235, 92, 255))
    w = 42
    izq, der, baja = 420, 724, 62          # plicas y cuanto sube la barra hacia la derecha
    arriba, alto = 330, 92
    L.relleno(redondear([(izq - w / 2, arriba), (der + w / 2, arriba - baja), (der + w / 2, arriba - baja + alto), (izq - w / 2, arriba + alto)], 24))
    for x, y in ((izq, 700), (der, 700 - baja)):
        L.relleno([(x - w / 2, arriba + 30 if x == izq else arriba - baja + 30), (x + w / 2, arriba + 30 if x == izq else arriba - baja + 30), (x + w / 2, y), (x - w / 2, y)])
        L.relleno(elipse(x + w / 2 - 86, y, 88, 66, -20))
    L.guardar("musica")


def mail():
    # Un sobre cerrado, con la solapa en V.
    L = Lienzo((45, 212, 191, 255))
    L.trazo(redondear([(218, 310), (806, 310), (806, 714), (218, 714)], 70), w=56)
    L.trazo(redondear([(238, 346), (512, 560), (786, 346)], 56, cerrado=False), w=56)
    L.guardar("mail")


def imagenes():
    # Un marco de foto con una montaña y el sol.
    L = Lienzo((176, 140, 255, 255))
    L.trazo(redondear([(222, 270), (802, 270), (802, 754), (222, 754)], 80), w=56)
    L.relleno(redondear([(262, 714), (444, 500), (560, 626), (640, 548), (762, 714)], 30))
    L.circulo(650, 410, 58, fill=TINTA)
    L.guardar("imagenes")


if __name__ == "__main__":
    import sys
    if len(sys.argv) > 1:
        # Solo los pedidos, para no reescribir los demas.
        for n in sys.argv[1:]:
            globals()[n]()
        sys.exit()
    for f in (explorador, notas, pdf, tareas, desinstalador, ajustes, actualizador, descargas, video, musica, mail, imagenes):
        f()
    print("listo")

"""Imagenes del instalador (Inno Setup), en los tamanos que pide para cada escala de pantalla.

Uso, desde la raiz:  python installer/generar_imagenes.py
Deja installer/img/lado-*.bmp (bienvenida y final) y installer/img/logo-*.bmp (esquina).
"""
from pathlib import Path

from PIL import Image, ImageDraw

RAIZ = Path(__file__).resolve().parent.parent
PNG = RAIZ / "assets" / "logo" / "apps" / "png"
SALE = Path(__file__).resolve().parent / "img"
APPS = ["explorador", "notas", "pdf", "descargas", "video", "musica", "tareas", "actualizador", "desinstalador"]
ARRIBA, ABAJO = (13, 22, 19), (18, 74, 52)


def icono(nombre, lado):
    return Image.open(PNG / f"vantel-{nombre}-1024.png").convert("RGBA").resize((lado, lado), Image.LANCZOS)


def lado(w, h):
    img = Image.new("RGBA", (w, h))
    d = ImageDraw.Draw(img)
    for y in range(h):
        k = y / (h - 1)
        d.line([(0, y), (w, y)], fill=tuple(round(a + (b - a) * k) for a, b in zip(ARRIBA, ABAJO)) + (255,))
    grande = round(w * 0.46)
    img.alpha_composite(icono("vantel", grande), ((w - grande) // 2, round(h * 0.13)))
    # Las nueve apps, en tres filas.
    chico, paso = round(w * 0.19), round(w * 0.27)
    x0, y0 = (w - paso * 2 - chico) // 2, round(h * 0.50)
    for i, a in enumerate(APPS):
        img.alpha_composite(icono(a, chico), (x0 + paso * (i % 3), y0 + paso * (i // 3)))
    return img.convert("RGB")


def main():
    SALE.mkdir(exist_ok=True)
    for w, h in [(164, 314), (246, 459), (328, 604), (410, 797)]:
        lado(w, h).save(SALE / f"lado-{w}.bmp")
    for n in (55, 83, 110, 138):
        # La esquina del instalador es blanca en el estilo claro.
        img = Image.new("RGBA", (n, n), (255, 255, 255, 255))
        img.alpha_composite(icono("vantel", n))
        img.convert("RGB").save(SALE / f"logo-{n}.bmp")


if __name__ == "__main__":
    main()

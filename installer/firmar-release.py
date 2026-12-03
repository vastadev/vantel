"""Firma una release de Vantel antes de subirla a /mod (paso 4 del 02/12/2026).

Uso:   python installer\\firmar-release.py <version> <canal> <ruta-del-instalador>
Ej.:   python installer\\firmar-release.py 0.2.5 stable salida\\vantel-setup-0.2.5.exe

Muestra el sha256 del instalador y la firma (base64) del texto
"vantel-release|<version>|<canal>|<sha256>". Esa firma se pega en el campo
"Firma" de /mod al subir la release; la app (desde la 0.2.5) no instala nada
sin una firma valida.

La clave PRIVADA vive fuera del repo y del servidor:
(respaldo en pendrive, nunca en el repo ni en el chat).
"""
import base64
import hashlib
import os
import sys

from cryptography.hazmat.primitives import serialization

CLAVE_PRIVADA = os.environ.get("VANTEL_CLAVE_RELEASE", "")


def main() -> int:
    if len(sys.argv) != 4:
        print(__doc__)
        return 2
    version, canal, ruta = sys.argv[1], sys.argv[2], sys.argv[3]
    if not os.path.exists(CLAVE_PRIVADA):
        print("No encuentro la clave privada en:", CLAVE_PRIVADA)
        return 1
    if not os.path.exists(ruta):
        print("No encuentro el instalador:", ruta)
        return 1
    sha = hashlib.sha256()
    with open(ruta, "rb") as f:
        for bloque in iter(lambda: f.read(1024 * 1024), b""):
            sha.update(bloque)
    digest = sha.hexdigest()
    with open(CLAVE_PRIVADA, "rb") as f:
        priv = serialization.load_pem_private_key(f.read(), password=None)
    texto = f"vantel-release|{version}|{canal}|{digest}"
    firma = base64.b64encode(priv.sign(texto.encode())).decode()
    print(f"archivo:  {ruta}")
    print(f"version:  {version}  canal: {canal}")
    print(f"sha256:   {digest}")
    print(f"firma:    {firma}")
    print()
    print("En /mod al subir la release: pega la firma en el campo Firma.")
    return 0


if __name__ == "__main__":
    sys.exit(main())

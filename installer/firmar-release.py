"""Firma una release de Vantel antes de publicarla en GitHub.

Uso:   python installer\\firmar-release.py <version> <ruta-del-instalador>
Ej.:   python installer\\firmar-release.py 1.0.2 salida\\Vantel-Setup.exe

Calcula el sha256 del instalador, firma el texto
"vantel-release|<version>|stable|<sha256>" y deja al lado del instalador
el archivo <instalador>.sig (lineas version=, sha256= y firma=). Adjunta al
release de GitHub los dos archivos: Vantel-Setup.exe y Vantel-Setup.exe.sig.
La app no instala nada sin una firma valida.

La clave PRIVADA vive fuera del repo. Su ruta se pasa en la variable de
entorno VANTEL_CLAVE_RELEASE.
"""
import base64
import hashlib
import os
import sys

from cryptography.hazmat.primitives import serialization

CLAVE_PRIVADA = os.environ.get("VANTEL_CLAVE_RELEASE", "")


def main() -> int:
    # Se acepta tambien la forma vieja "<version> <canal> <instalador>" (el canal ya no se usa).
    if len(sys.argv) == 4:
        version, ruta = sys.argv[1], sys.argv[3]
    elif len(sys.argv) == 3:
        version, ruta = sys.argv[1], sys.argv[2]
    else:
        print(__doc__)
        return 2
    version = version.lstrip("vV")
    if not os.path.exists(CLAVE_PRIVADA):
        print("No encuentro la clave privada (variable VANTEL_CLAVE_RELEASE).")
        return 1
    if not os.path.exists(ruta):
        print("No encuentro el instalador:", ruta)
        return 1
    if os.path.basename(ruta) != "Vantel-Setup.exe":
        print("Aviso: en el release el instalador tiene que llamarse Vantel-Setup.exe.")
    sha = hashlib.sha256()
    with open(ruta, "rb") as f:
        for bloque in iter(lambda: f.read(1024 * 1024), b""):
            sha.update(bloque)
    digest = sha.hexdigest()
    with open(CLAVE_PRIVADA, "rb") as f:
        priv = serialization.load_pem_private_key(f.read(), password=None)
    texto = f"vantel-release|{version}|stable|{digest}"
    firma = base64.b64encode(priv.sign(texto.encode())).decode()
    sig = ruta + ".sig"
    with open(sig, "w", encoding="ascii", newline="\n") as f:
        f.write(f"version={version}\nsha256={digest}\nfirma={firma}\n")
    print(f"archivo:  {ruta}")
    print(f"version:  {version}")
    print(f"sha256:   {digest}")
    print(f"firma:    {firma}")
    print(f"guardado: {sig}")
    print()
    print("Adjunta al release de GitHub (tag v%s): Vantel-Setup.exe y Vantel-Setup.exe.sig." % version)
    return 0


if __name__ == "__main__":
    sys.exit(main())

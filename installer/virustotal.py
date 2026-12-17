"""Sube un instalador YA PUBLICO a VirusTotal y guarda que motores lo detectan.

Uso:  VT_API_KEY=... python installer/virustotal.py Vantel-Setup.exe [informe.md]

Todo lo que se sube a VirusTotal queda disponible para sus socios: usarlo solo con lo que se va a
publicar. No cambia el archivo ni falla por tener detecciones: sirve para comparar versiones y saber
a que laboratorio hay que avisarle.
"""
import hashlib
import json
import os
import sys
import time
import urllib.error
import urllib.request
import uuid

API = "https://www.virustotal.com/api/v3"


def pedir(ruta, datos=None, tipo=None):
    h = {"x-apikey": os.environ["VT_API_KEY"], "accept": "application/json"}
    if tipo:
        h["content-type"] = tipo
    with urllib.request.urlopen(urllib.request.Request(ruta if ruta.startswith("http") else API + ruta, data=datos, headers=h), timeout=300) as r:
        return json.load(r)


def main():
    if len(sys.argv) < 2 or not os.environ.get("VT_API_KEY"):
        print(__doc__)
        return 2
    datos = open(sys.argv[1], "rb").read()
    sha = hashlib.sha256(datos).hexdigest()
    try:
        pedir(f"/files/{sha}")
    except urllib.error.HTTPError as e:
        if e.code != 404:
            raise
        # Mas de 32 MB se sube a una direccion aparte.
        url = pedir("/files/upload_url")["data"] if len(datos) > 32 * 1024 * 1024 else "/files"
        b = uuid.uuid4().hex
        cuerpo = f'--{b}\r\nContent-Disposition: form-data; name="file"; filename="{os.path.basename(sys.argv[1])}"\r\nContent-Type: application/octet-stream\r\n\r\n'.encode() + datos + f"\r\n--{b}--\r\n".encode()
        pedir(url, cuerpo, f"multipart/form-data; boundary={b}")
    for _ in range(40):
        try:
            a = pedir(f"/files/{sha}")["data"]["attributes"]
            if sum(a["last_analysis_stats"].values()) > 40:
                break
        except urllib.error.HTTPError as e:
            if e.code not in (404, 429):
                raise
        time.sleep(30)
    else:
        print("VirusTotal no termino a tiempo: https://www.virustotal.com/gui/file/" + sha)
        return 0
    malos = {m: r["result"] for m, r in a["last_analysis_results"].items() if r["category"] in ("malicious", "suspicious")}
    t = [f"# {os.path.basename(sys.argv[1])}", "", f"`{sha}`", "", f"**{len(malos)}** detecciones de {sum(a['last_analysis_stats'].values())} motores. [Ver en VirusTotal](https://www.virustotal.com/gui/file/{sha})", ""]
    t += [f"- {m}: `{r}`" for m, r in sorted(malos.items())]
    texto = "\n".join(t) + "\n"
    print(texto)
    if len(sys.argv) > 2:
        open(sys.argv[2], "w", encoding="utf-8").write(texto)
    return 0


if __name__ == "__main__":
    sys.exit(main())

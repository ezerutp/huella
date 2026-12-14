#!/usr/bin/env python3
"""Convierte un informe PDF de Turnitin en un archivo de referencia para `huella calibrar`.

El informe trae el documento como imágenes con las coincidencias resaltadas en colores, un
número de fuente encima del inicio de cada coincidencia y, al final, la lista de fuentes.
Este script:

1. lee la lista de fuentes y el índice total (texto del PDF);
2. ubica los números de fuente en cada página (texto del PDF, con posición);
3. renderiza las páginas y pasa OCR (tesseract) para tener cada palabra con su caja;
4. marca las palabras con fondo de color y les asigna la fuente del número más cercano;
5. alinea lo reconocido con el texto real del documento (`huella leer --salida json`), de modo
   que cada marca queda como una frase exacta del documento.

Uso:
    herramientas/turnitin.py informe.pdf documento.docx > referencia.json

Necesita `pdftotext` y `pdftoppm` (poppler), `tesseract` con el idioma `spa` y el binario
`huella` (o la variable HUELLA). Solo usa la biblioteca estándar y Pillow.
"""

from __future__ import annotations

import colorsys
import csv
import difflib
import io
import json
import os
import re
import subprocess
import sys
import tempfile
import unicodedata
from dataclasses import dataclass
from pathlib import Path

from PIL import Image

DPI = 200
PUNTOS = 72.0


# ---------------------------------------------------------------------------------------
# Texto


def normalizar(palabra: str) -> str:
    """Minúsculas, sin tildes y sin signos: así se comparan OCR y documento."""
    p = unicodedata.normalize("NFKD", palabra.lower())
    p = "".join(c for c in p if not unicodedata.combining(c))
    return re.sub(r"[^\w]", "", p)


def palabras_con_posicion(texto: str) -> list[tuple[str, int, int]]:
    return [(m.group(), m.start(), m.end()) for m in re.finditer(r"\S+", texto)]


# ---------------------------------------------------------------------------------------
# Lista de fuentes


TIPOS = {
    "Fuente de Internet": "internet",
    "Publicación": "publicacion",
    "Trabajo del estudiante": "estudiante",
}


def fuentes_e_indice(pdf: Path) -> tuple[int | None, list[dict], dict]:
    texto = subprocess.run(
        ["pdftotext", "-layout", str(pdf), "-"], capture_output=True, text=True, check=True
    ).stdout
    inicio = texto.find("INFORME DE ORIGINALIDAD")
    resumen = texto[inicio:] if inicio >= 0 else texto
    indice = None
    m = re.search(r"(\d+)\s*%\s*\n\s*INDICE DE SIMILITUD", resumen)
    if m:
        indice = int(m.group(1))

    fuentes: list[dict] = []
    lineas = resumen[resumen.find("FUENTES PRIMARIAS") :].splitlines()
    actual: dict | None = None
    for linea in lineas:
        s = linea.strip()
        if not s:
            continue
        if re.fullmatch(r"\d{1,3}", s):
            # A veces el número queda debajo del nombre: completa la fuente sin número.
            if actual is not None and actual["numero"] is None:
                actual["numero"] = int(s)
            else:
                actual = {"numero": int(s), "nombre": "", "tipo": None, "porcentaje": None}
                fuentes.append(actual)
            continue
        if actual is None:
            continue
        completa = actual["tipo"] is not None and actual["porcentaje"] is not None
        if completa and not s.startswith("Excluir"):
            actual = {"numero": None, "nombre": "", "tipo": None, "porcentaje": None}
            fuentes.append(actual)
        tipo = next((v for k, v in TIPOS.items() if k in s), None)
        porcentaje = re.search(r"(<\s*1|\d+)\s*%\s*$", s)
        if porcentaje:
            valor = porcentaje.group(1).replace(" ", "")
            actual["porcentaje"] = 0.5 if valor.startswith("<") else float(valor)
            s = s[: porcentaje.start()].strip()
        if tipo:
            actual["tipo"] = tipo
            s = s.replace(next(k for k, v in TIPOS.items() if v == tipo), "").strip()
        if s and not s.startswith("Excluir"):
            actual["nombre"] = (actual["nombre"] + " " + s).strip()
    # Las páginas en blanco del final o un número suelto no son fuentes.
    fuentes = [f for f in fuentes if f["numero"] is not None and (f["nombre"] or f["tipo"])]

    opciones = {}
    for clave, patron in (
        ("excluir_citas", r"Excluir citas\s+(\w+)"),
        ("excluir_bibliografia", r"Excluir bibliografía\s+(\w+)"),
        ("excluir_coincidencias", r"Excluir coincidencias\s+(\w+)"),
    ):
        m = re.search(patron, resumen)
        if m:
            opciones[clave] = m.group(1).lower() != "apagado"
    return indice, fuentes, opciones


# ---------------------------------------------------------------------------------------
# Páginas


@dataclass
class Etiqueta:
    numero: int
    x: float
    y: float
    caja: tuple[int, int, int, int] = (0, 0, 0, 0)
    color: tuple[int, int, int] | None = None


@dataclass
class Palabra:
    texto: str
    pagina: int
    x0: int
    y0: int
    x1: int
    y1: int
    color: tuple[int, int, int] | None = None
    fuente: int | None = None


def etiquetas(pdf: Path, pagina: int) -> list[Etiqueta]:
    salida = subprocess.run(
        ["pdftotext", "-bbox", "-f", str(pagina), "-l", str(pagina), str(pdf), "-"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    escala = DPI / PUNTOS
    res = []
    for m in re.finditer(
        r'<word xMin="([\d.]+)" yMin="([\d.]+)" xMax="([\d.]+)" yMax="([\d.]+)">(\d+)</word>',
        salida,
    ):
        x0, y0, x1, y1 = (float(m.group(i)) * escala for i in range(1, 5))
        margen = DPI / PUNTOS * 2.5
        res.append(
            Etiqueta(
                int(m.group(5)),
                (x0 + x1) / 2,
                (y0 + y1) / 2,
                (int(x0 - margen), int(y0 - margen), int(x1 + margen), int(y1 + margen)),
            )
        )
    return res


def es_pagina_de_documento(pdf: Path, pagina: int) -> bool:
    texto = subprocess.run(
        ["pdftotext", "-f", str(pagina), "-l", str(pagina), str(pdf), "-"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    return "INFORME DE ORIGINALIDAD" not in texto and "FUENTES PRIMARIAS" not in texto


def renderizar(pdf: Path, pagina: int, carpeta: Path) -> Path:
    base = carpeta / f"p{pagina}"
    subprocess.run(
        ["pdftoppm", "-r", str(DPI), "-f", str(pagina), "-l", str(pagina), "-png",
         "-singlefile", str(pdf), str(base)],
        check=True,
    )
    return base.with_suffix(".png")


def ocr(imagen: Path, pagina: int) -> list[Palabra]:
    tesseract = os.environ.get("TESSERACT", "tesseract")
    salida = subprocess.run(
        [tesseract, str(imagen), "-", "-l", "spa", "--psm", "4", "-c", "tessedit_create_tsv=1"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    res = []
    for fila in csv.DictReader(io.StringIO(salida), delimiter="\t", quoting=csv.QUOTE_NONE):
        texto = (fila.get("text") or "").strip()
        if not texto or fila.get("level") != "5":
            continue
        x, y, w, h = (int(fila[k]) for k in ("left", "top", "width", "height"))
        res.append(Palabra(texto, pagina, x, y, x + w, y + h))
    return res


def pixeles(img: Image.Image) -> list[tuple[int, int, int]]:
    datos = getattr(img, "get_flattened_data", None) or img.getdata
    return list(datos())


def saturacion(c: tuple[int, int, int]) -> float:
    return colorsys.rgb_to_hsv(*(v / 255 for v in c))[1]


def fondo(img: Image.Image, x0: int, y0: int, x1: int, y1: int) -> tuple[int, int, int] | None:
    """Color de fondo de una caja (sin los píxeles oscuros de las letras), o `None` si es
    blanco o gris."""
    caja = img.crop((max(0, x0 - 1), max(0, y0 - 2), x1 + 1, y1 + 2)).convert("RGB")
    claros = [p for p in pixeles(caja) if sum(p) > 3 * 150]
    if len(claros) < 10:
        return None
    claros.sort(key=sum)
    medio = claros[len(claros) // 2]
    return medio if saturacion(medio) > 0.08 else None


def color_de_etiqueta(img: Image.Image, e: Etiqueta) -> tuple[int, int, int] | None:
    """Las etiquetas son un recuadro de color con el número en blanco."""
    r = int(DPI / PUNTOS * 6)
    caja = img.crop((int(e.x - r), int(e.y - r), int(e.x + r), int(e.y + r))).convert("RGB")
    saturados = [p for p in pixeles(caja) if saturacion(p) > 0.3 and sum(p) < 3 * 230]
    if not saturados:
        return None
    saturados.sort(key=lambda p: colorsys.rgb_to_hsv(*(v / 255 for v in p))[0])
    return saturados[len(saturados) // 2]


def tapar_etiquetas(img: Image.Image, es: list[Etiqueta]) -> Image.Image:
    """Pinta cada recuadro de número con el fondo de su alrededor: el recuadro tapa el
    comienzo de la primera palabra y confunde al OCR y al color de fondo."""
    limpia = img.convert("RGB").copy()
    for e in es:
        x0, y0, x1, y1 = e.caja
        alto = y1 - y0
        alrededor = (
            pixeles(limpia.crop((x1 + 2, y0 + alto // 2, x1 + 2 + alto, y1 + alto // 2)))
            + pixeles(limpia.crop((x0 - 2 - alto, y0 + alto // 2, x0 - 2, y1 + alto // 2)))
        )
        claros = sorted((p for p in alrededor if sum(p) > 3 * 150), key=sum)
        relleno = claros[len(claros) // 2] if claros else (255, 255, 255)
        limpia.paste(relleno, (x0, y0, x1, y1))
    return limpia


def completar_bajo_etiquetas(palabras: list[Palabra], es: list[Etiqueta]) -> None:
    """La palabra que queda bajo un número pierde parte de su fondo: toma el color de la
    siguiente si esta está resaltada y en la misma línea."""
    for i, p in enumerate(palabras[:-1]):
        siguiente = palabras[i + 1]
        if p.color is not None or siguiente.color is None or abs(siguiente.y0 - p.y0) > DPI * 0.1:
            continue
        if any(
            e.caja[0] < p.x1 + DPI * 0.05
            and p.x0 - DPI * 0.05 < e.caja[2]
            and e.caja[1] < p.y1
            and p.y0 - DPI * 0.15 < e.caja[3]
            for e in es
        ):
            p.color = siguiente.color


def tono(c: tuple[int, int, int]) -> float:
    return colorsys.rgb_to_hsv(*(v / 255 for v in c))[0]


def distancia_tono(a: tuple[int, int, int], b: tuple[int, int, int]) -> float:
    d = abs(tono(a) - tono(b))
    return min(d, 1 - d)


def asignar_fuentes(palabras: list[Palabra], etiquetas_por_pagina: dict[int, list[Etiqueta]]):
    """Cada tramo seguido de palabras del mismo color toma el número más cercano antes de
    su inicio (en orden de lectura) con el mismo tono; si en la página no hay ninguno (el
    tramo viene de la página anterior), sigue con la última fuente de ese tono."""
    linea = DPI * 0.12
    usadas: set[tuple[int, int]] = set()

    def antes(e: Etiqueta, p: Palabra) -> bool:
        return e.y < p.y0 - linea or (e.y < p.y1 + linea * 0.2 and e.x <= p.x1)

    anterior: Palabra | None = None
    ultima_por_color: list[tuple[tuple[int, int, int], int]] = []
    for p in palabras:
        if p.color is None:
            anterior = None
            continue
        continua = (
            anterior is not None
            and anterior.color is not None
            and anterior.fuente is not None
            and distancia_tono(anterior.color, p.color) < 0.04
        )
        if continua:
            p.fuente = anterior.fuente
        else:
            candidatas = [
                e
                for e in etiquetas_por_pagina.get(p.pagina, [])
                if e.color is not None
                and distancia_tono(e.color, p.color) < 0.05
                and antes(e, p)
                and p.y0 - e.y < DPI * 1.5
            ]
            libres = [e for e in candidatas if (p.pagina, id(e)) not in usadas] or candidatas
            if libres:
                mejor = max(libres, key=lambda e: (round(e.y / linea), e.x))
                usadas.add((p.pagina, id(mejor)))
                p.fuente = mejor.numero
            else:
                for color, numero in reversed(ultima_por_color):
                    if distancia_tono(color, p.color) < 0.03:
                        p.fuente = numero
                        break
        if p.fuente is not None:
            ultima_por_color.append((p.color, p.fuente))
        anterior = p


# ---------------------------------------------------------------------------------------
# Alineación con el documento


def palabras_del_documento(documento: Path) -> list[dict]:
    huella = os.environ.get("HUELLA", "huella")
    datos = json.loads(
        subprocess.run(
            [huella, "leer", str(documento), "--salida", "json"],
            capture_output=True,
            text=True,
            check=True,
        ).stdout
    )
    res = []
    for i, b in enumerate(datos["bloques"]):
        for texto, ini, fin in palabras_con_posicion(b["texto"]):
            if normalizar(texto):
                res.append({"bloque": i, "inicio": ini, "fin": fin, "texto": texto})
    return res, datos["bloques"]


def alinear(ocr_palabras: list[Palabra], doc: list[dict]) -> list[int | None]:
    """Fuente de Turnitin para cada palabra del documento (o `None`)."""
    a = [normalizar(p.texto) for p in ocr_palabras]
    b = [normalizar(d["texto"]) for d in doc]
    marca: list[int | None] = [None] * len(doc)
    m = difflib.SequenceMatcher(None, a, b, autojunk=False)
    for etiqueta, i0, i1, j0, j1 in m.get_opcodes():
        if etiqueta == "equal":
            for k in range(i1 - i0):
                marca[j0 + k] = ocr_palabras[i0 + k].fuente
        elif etiqueta == "replace" and (i1 - i0) == (j1 - j0):
            # Errores de OCR palabra a palabra.
            for k in range(i1 - i0):
                marca[j0 + k] = ocr_palabras[i0 + k].fuente
    return marca


def marcas(doc: list[dict], bloques: list[dict], marca: list[int | None]) -> list[dict]:
    """Tramos seguidos de la misma fuente dentro de un bloque, como texto exacto."""
    res = []
    i = 0
    while i < len(doc):
        if marca[i] is None:
            i += 1
            continue
        j = i
        while (
            j + 1 < len(doc)
            and marca[j + 1] == marca[i]
            and doc[j + 1]["bloque"] == doc[i]["bloque"]
        ):
            j += 1
        bloque = bloques[doc[i]["bloque"]]["texto"]
        res.append(
            {
                "fuente": marca[i],
                "bloque": doc[i]["bloque"],
                "texto": bloque[doc[i]["inicio"] : doc[j]["fin"]],
            }
        )
        i = j + 1
    return res


# ---------------------------------------------------------------------------------------


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    pdf, documento = Path(sys.argv[1]), Path(sys.argv[2])
    indice, fuentes, opciones = fuentes_e_indice(pdf)
    paginas = int(
        re.search(
            r"Pages:\s+(\d+)",
            subprocess.run(["pdfinfo", str(pdf)], capture_output=True, text=True).stdout,
        ).group(1)
    )
    todas: list[Palabra] = []
    etiquetas_por_pagina: dict[int, list[Etiqueta]] = {}
    with tempfile.TemporaryDirectory() as carpeta:
        for n in range(1, paginas + 1):
            if not es_pagina_de_documento(pdf, n):
                continue
            imagen = renderizar(pdf, n, Path(carpeta))
            img = Image.open(imagen)
            es = etiquetas(pdf, n)
            for e in es:
                e.color = color_de_etiqueta(img, e)
            etiquetas_por_pagina[n] = es
            img = tapar_etiquetas(img, es)
            img.save(imagen)
            palabras = ocr(imagen, n)
            for p in palabras:
                p.color = fondo(img, p.x0, p.y0, p.x1, p.y1)
            completar_bajo_etiquetas(palabras, es)
            todas.extend(palabras)
            print(f"página {n}: {len(palabras)} palabras, {len(es)} etiquetas", file=sys.stderr)
    asignar_fuentes(todas, etiquetas_por_pagina)
    doc, bloques = palabras_del_documento(documento)
    marca = alinear(todas, doc)
    resultado = {
        "documento": documento.name,
        "indice": indice,
        "opciones": opciones,
        "fuentes": fuentes,
        "marcas": marcas(doc, bloques, marca),
    }
    json.dump(resultado, sys.stdout, ensure_ascii=False, indent=1)
    sys.stdout.write("\n")
    marcadas = sum(1 for m in marca if m is not None)
    print(
        f"{marcadas} de {len(doc)} palabras del documento marcadas "
        f"({100 * marcadas / max(1, len(doc)):.1f} %), índice de Turnitin {indice} %",
        file=sys.stderr,
    )


if __name__ == "__main__":
    main()

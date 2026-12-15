"""Read a layered PDF or the PDF representation of an Illustrator file. No writes to the source."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unicodedata

try:
    import pymupdf as pdf
except ImportError:
    sys.exit("Falta PyMuPDF. Instala el lector con python -m pip install pymupdf")

pdf.TOOLS.mupdf_display_errors(False)
pdf.TOOLS.mupdf_display_warnings(False)


def send(header, image=b""):
    sys.stdout.buffer.write(json.dumps(header, allow_nan=False).encode("ascii") + b"\n" + image)


def layer_key(name):
    name = unicodedata.normalize("NFKD", name.casefold()).encode("ascii", "ignore").decode()
    return re.findall("[a-z]+", name)


def set_visible(doc, layers, selected):
    for layer in layers:
        doc.set_layer_ui_config(layer["number"], 0 if layer["number"] in selected else 2)
    for layer in doc.layer_ui_configs():
        if layer["type"] != "label" and bool(layer["on"]) != (layer["number"] in selected):
            raise ValueError("No se pudieron separar las capas bloqueadas del archivo.")


def curves(page, name):
    # get_drawings returns page-space points, including group and form transforms.
    # get_pixmap includes page rotation, so apply that same rotation to all points.
    matrix = page.rotation_matrix
    result = []
    for path in page.get_drawings():
        if path.get("layer") != name or path["type"] not in ("s", "fs"):
            continue
        rgb = path.get("color") or (0, 0, 0)
        dashed = bool((path.get("dashes") or "").split("]")[0].strip("[ "))
        start = last = None

        def add(*points):
            nonlocal start, last
            if last != points[0]:
                start = points[0]
            last = points[-1]
            result.append([rgb, dashed, [list(point * matrix) for point in points]])

        for item in path["items"]:
            if item[0] in ("l", "c"):
                add(*item[1:])
            elif item[0] in ("re", "qu"):
                rect = item[1]
                corners = (rect.tl, rect.tr, rect.br, rect.bl, rect.tl) if item[0] == "re" else (
                    rect.ul, rect.ur, rect.lr, rect.ll, rect.ul)
                for a, b in zip(corners, corners[1:]):
                    add(a, b)
            else:
                raise ValueError("El troquel contiene un tipo de curva no admitido.")
        if path.get("closePath") and start is not None and last != start:
            add(last, start)
    return result


@contextmanager
def layered_file(path, bridge):
    if not bridge:
        with path.open("rb") as fp:
            if b"%PDF-" not in fp.read(1024):
                if path.suffix.casefold() == ".pdf":
                    raise ValueError("El archivo no contiene un PDF válido.")
                raise ValueError("Este AI no tiene representación PDF. Guarda una copia compatible con PDF o usa Illustrator.")
        yield path
        return

    # Native Illustrator is opt-in. Pass only a private copy to the COM host.
    if os.name != "nt" or path.suffix.casefold() != ".ai":
        raise ValueError("La lectura con Illustrator requiere un archivo AI en Windows.")
    with tempfile.TemporaryDirectory(prefix="troqueles_ai_") as folder:
        source = Path(folder) / "entrada.ai"
        target = Path(folder) / "capas.pdf"
        shutil.copyfile(path, source)
        script = bridge.replace("__INPUT__", json.dumps(source.as_posix())).replace(
            "__OUTPUT__", json.dumps(target.as_posix()))
        powershell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
        command = """$ErrorActionPreference = 'Stop'
$ai = New-Object -ComObject Illustrator.Application
$stream = New-Object IO.MemoryStream
[Console]::OpenStandardInput().CopyTo($stream)
$scriptText = [Text.Encoding]::UTF8.GetString($stream.ToArray())
$result = $ai.DoJavaScript($scriptText)
if ($result -ne 'OK') { exit 1 }
"""
        result = subprocess.run([powershell, "-NoProfile", "-NonInteractive", "-Command", command],
                                input=script.encode("utf-8"), capture_output=True,
                                creationflags=subprocess.CREATE_NO_WINDOW)
        if result.returncode or not target.is_file():
            raise ValueError("Illustrator no pudo exportar las capas de la copia. Comprueba Illustrator, fuentes y enlaces.")
        yield target


def read_ai(doc, config, native):
    if doc.needs_pass or not doc.page_count:
        raise ValueError("El archivo está protegido o no contiene páginas.")
    layers = [item for item in doc.layer_ui_configs() if item["type"] != "label"]
    if not layers:
        if Path(sys.argv[1]).suffix.casefold() == ".pdf":
            raise ValueError("Este PDF no tiene capas separadas. Para separar el troquel de la gráfica, exporta el PDF conservando las capas y los trazos vectoriales del troquel.")
        raise ValueError("El AI no incluye capas PDF. Guarda con «Crear archivo compatible con PDF» y conserva las capas.")
    names = [item["text"] for item in layers]
    candidates = [i for i, name in enumerate(names)
                  if set(layer_key(name)).intersection(("troquel", "tq", "dieline"))]
    exact = [i for i in candidates if layer_key(names[i]) in (["troquel"], ["tq"], ["dieline"])]
    candidates = exact or candidates
    auto = not config or not config.get("names")
    if auto and (len(candidates) != 1 or doc.page_count > 1):
        send(dict(names=names, pages=doc.page_count, die=(candidates or [0])[0], native=native))
        return
    page_num = 0 if auto else config["page"]
    die = candidates[0] if auto else config["die"]
    if not auto and config["names"] != names:
        previous = config["names"]
        if (not config.get("geometry") or len(set(previous)) != len(previous)
                or len(set(names)) != len(names) or previous[die] not in names):
            raise ValueError("La lista de capas ha cambiado. Vuelve a abrir el archivo para importarlas.")
        # When Illustrator reorders layers, keep overrides by name, never by position.
        die = names.index(previous[die])
        overrides = dict(zip(previous, config["visible"]))
        config["visible"] = [overrides.get(l["text"], bool(l["on"])) for l in layers]
    if names.count(names[die]) != 1:
        raise ValueError("Hay varias capas con el nombre del troquel. Asigna un nombre único en el original.")
    page = doc[page_num]
    die_id = layers[die]["number"]
    visible = [bool(l["on"]) and i != die for i, l in enumerate(layers)]
    if config and config.get("visible"):
        visible = config["visible"]
        if len(visible) != len(names):
            raise ValueError("La lista de capas no corresponde a este archivo.")
        visible[die] = False

    set_visible(doc, layers, {die_id})
    lines = curves(page, names[die])
    if not lines and auto and len(names) > 1:
        send(dict(names=names, pages=doc.page_count, die=die, native=native, empty=True))
        return
    if not lines:
        raise ValueError("La capa «%s» no contiene trazos vectoriales en esta página. Comprueba los trazos y la compatibilidad PDF." % names[die])
    if len(lines) > 25000:
        raise ValueError("Demasiados trazos. Selecciona solo la capa técnica del troquel.")
    fingerprint = hashlib.sha256(json.dumps(lines, allow_nan=False).encode()).hexdigest()
    if config and config.get("geometry") and config["geometry"] != fingerprint:
        raise ValueError("El troquel del archivo ha cambiado. Abre de nuevo el archivo para importar la nueva geometría.")

    set_visible(doc, layers, {l["number"] for l, on in zip(layers, visible) if on})
    # Limit the texture to the die plus a small bleed. Keep the actual, pixel-rounded
    # origin of the raster, not just the requested clip rectangle.
    xs, ys = zip(*(point for _, _, points in lines for point in points))
    bounds = pdf.Rect(min(xs), min(ys), max(xs), max(ys))
    clip = (bounds + (-3, -3, 3, 3)) & page.rect
    if clip.is_empty:
        raise ValueError("El troquel está fuera de la página.")
    scale = min(300 / 72, (int(sys.argv[2]) - 2) / max(clip.width, clip.height))
    pix = page.get_pixmap(matrix=pdf.Matrix(scale, scale), clip=clip, alpha=True, annots=False)
    png = pix.tobytes("png")
    source = dict(names=names, visible=visible, die=die, page=page_num, geometry=fingerprint,
                  artwork=hashlib.sha256(png).hexdigest(), native=native)
    send(dict(source=source, lines=lines, bounds=list(bounds),
              raster=[pix.x / scale, pix.y / scale, pix.width / scale, pix.height / scale]), png)


try:
    config, bridge = json.load(sys.stdin)
    with layered_file(Path(sys.argv[1]), bridge) as file:
        with pdf.open(str(file), filetype="pdf") as document:
            read_ai(document, config, bool(bridge))
except Exception as error:
    sys.exit(str(error) or "No se pudo interpretar el archivo.")

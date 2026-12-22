#!/usr/bin/env python3
"""Renders the mockups to PNG and collects them in one PDF with its page images.

Usage: CHROME=<headless chromium> OUT=<folder> [INTRO=<html file>] python3 docs/concept/render.py
Needs pdftoppm. One browser runs at a time.
"""
import os
import pathlib
import subprocess

CHROME = os.environ["CHROME"]
OUT = pathlib.Path(os.environ.get("OUT", "test-results/concept")).resolve()
SOURCE = pathlib.Path(__file__).with_name("mockups.html").resolve().as_uri()
# (screen, area, title, what to check)
PAGES = [
    ('dash', 'Verwaltung', 'Übersicht', 'Sind das die Zahlen, die man zuerst sehen will? Die Menüpunkte links (höchstens eine Ebene).'),
    ('event', 'Verwaltung', 'Veranstaltung anlegen', 'Reichen Name, Datum, Ort, Kartenart und Preis? Alles Seltene steckt unter „Weitere Einstellungen“.'),
    ('orders', 'Verwaltung', 'Zahlungen abhaken', 'Ist klar, was nach dem Hochladen erledigt ist und was noch zu tun bleibt?'),
    ('shop', 'Shop', 'Veranstaltungsseite', 'Aufbau der Seite, Kartenauswahl und die schwebende Leiste mit Summe und „Weiter“.'),
    ('checkout', 'Shop', 'Angaben und Bestellen', 'So wenige Felder wie möglich, Kauf ohne Konto. Die Anschrift erscheint nur, wenn die Rechnung sie braucht.'),
    ('done', 'Shop', 'Bestätigung mit Überweisungs-Code', 'Versteht man sofort, wie und bis wann man zahlt? (Code und Konto sind Platzhalter.)'),
    ('mini', 'Mini-Shop', 'Karten wählen auf einer fremden Website', 'Der gestrichelte Rahmen markiert den Mini-Shop, er gehört nicht zur Gestaltung.'),
    ('minidone', 'Mini-Shop', 'Fertig, ohne die Website zu verlassen', 'Die ganze Bestellung samt Zahlungsangaben bleibt im Kasten.'),
]
# name: (width, height, scale)
DEVICES = {"desktop": (1280, 860, 2), "mobile": (390, 844, 2)}
CSS = """
  @page{size:297mm 210mm;margin:0}
  body{margin:0;font-family:"Helvetica Neue",Arial,sans-serif;color:#1d1d1f}
  section{width:297mm;height:209.5mm;padding:9mm 12mm;box-sizing:border-box;break-after:page;overflow:hidden}
  section:last-child{break-after:auto}
  .kicker{font-size:10pt;color:#55555c}h1{font-size:18pt;margin:1mm 0}.check{font-size:11pt;margin:0 0 3mm}
  .row{display:flex;gap:5mm;justify-content:center;margin-bottom:3mm}figure{margin:0;text-align:center}
  img{display:block;margin:0 auto;border:.3mm solid #b8b8c0;border-radius:2mm}figcaption{font-size:9pt;color:#55555c;margin-top:1mm}
  .phones img{border-radius:4mm}
"""


def chrome(*args):
    subprocess.run([CHROME, "--headless", "--disable-gpu", "--hide-scrollbars", "--virtual-time-budget=2000", *args],
                   check=True, capture_output=True, timeout=300)


def shoot(name, query, width, height, scale):
    target = OUT / "raw" / f"{name}.png"
    if not target.exists():
        chrome(f"--window-size={width},{height}", f"--force-device-scale-factor={scale}",
               f"--screenshot={target}", f"{SOURCE}?{query}")
        print(name, flush=True)


def image(name, width):
    return f'<img src="raw/{name}.png" style="width:{width}mm">'


def head(kicker, title, check):
    return f'<div class="kicker">{kicker}</div><h1>{title}</h1><p class="check"><b>Hier prüfen:</b> {check}</p>'


def figures(screen, device, width):
    return "".join(f"<figure>{image(f'{screen}-{device}-{theme}', width)}<figcaption>{label}, {word}</figcaption></figure>"
                   for label in ["Rechner" if device == "desktop" else "Handy"]
                   for theme, word in (("light", "hell"), ("dark", "dunkel")))


(OUT / "raw").mkdir(parents=True, exist_ok=True)
for screen, *_ in PAGES:
    for theme in ("light", "dark"):
        for device, size in DEVICES.items():
            shoot(f"{screen}-{device}-{theme}", f"screen={screen}&theme={theme}", *size)
for theme in ("light", "dark"):
    shoot(f"colors-{theme}", f"screen=colors&theme={theme}", 1100, 600, 2)

colors = (f"<section>{head('Deine Wahl', 'Welche Hauptfarbe: Rot, Senfgelb oder Grün?', 'Farbe und Zeichen (abgerissene Karte mit B), auch ganz klein, oben hell, unten dunkel. Alle anderen Bilder sind in Rot gezeigt.')}"
          f"<figure>{image('colors-light', 154)}</figure><figure style=\"margin-top:3mm\">{image('colors-dark', 154)}</figure></section>")
screens = "".join(
    f"<section>{head(f'{area} · Entwurf mit Beispieldaten', title, check)}"
    f'<div class="row">{figures(screen, "desktop", 124)}</div><div class="row phones">{figures(screen, "mobile", 36)}</div></section>'
    for screen, area, title, check in PAGES)
# Optional first page with the concept summary; its text is kept outside the repository.
intro = pathlib.Path(os.environ["INTRO"]).read_text() if os.environ.get("INTRO") else ""
html = OUT / "concept.html"
html.write_text(f'<!doctype html><html lang="de"><meta charset="utf-8"><style>{CSS}</style>{intro}{colors}{screens}</html>')
pdf = OUT / "concept.pdf"
chrome("--no-pdf-header-footer", f"--print-to-pdf={pdf}", html.as_uri())
subprocess.run(["pdftoppm", "-r", "170", "-png", str(pdf), str(OUT / "page")], check=True)
print(f"PDF and page images in {OUT}")

// Renders the mockups to PNG and collects them in one PDF with its page images.
// Usage: PLAYWRIGHT_DIR=<folder with node_modules/playwright> OUT=<folder> [INTRO=<html file>] node docs/concept/render.mjs
import { createRequire } from 'node:module';
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

const require = createRequire(`${process.env.PLAYWRIGHT_DIR}/package.json`);
const { chromium } = require('playwright');
const OUT = process.env.OUT ?? 'test-results/concept';
const SOURCE = new URL('mockups.html', import.meta.url).href;
mkdirSync(`${OUT}/raw`, { recursive: true });

// [screen, area, title, what to check]
const PAGES = [
  ['dash', 'Verwaltung', 'Übersicht', 'Sind das die Zahlen, die man zuerst sehen will? Die Menüpunkte links (höchstens eine Ebene).'],
  ['event', 'Verwaltung', 'Veranstaltung anlegen', 'Reichen Name, Datum, Ort, Kartenart und Preis? Alles Seltene steckt unter „Weitere Einstellungen“.'],
  ['orders', 'Verwaltung', 'Zahlungen abhaken', 'Ist klar, was nach dem Hochladen erledigt ist und was noch zu tun bleibt?'],
  ['shop', 'Shop', 'Veranstaltungsseite', 'Aufbau der Seite, Kartenauswahl und die schwebende Leiste mit Summe und „Weiter“.'],
  ['checkout', 'Shop', 'Angaben und Bestellen', 'So wenige Felder wie möglich, Kauf ohne Konto. Am Handy entfällt die Anschrift, wenn die Rechnung sie nicht braucht.'],
  ['done', 'Shop', 'Bestätigung mit Überweisungs-Code', 'Versteht man sofort, wie und bis wann man zahlt? (Code und Konto sind Platzhalter.)'],
  ['mini', 'Mini-Shop', 'Karten wählen auf einer fremden Website', 'Der gestrichelte Rahmen markiert den Mini-Shop, er gehört nicht zur Gestaltung.'],
  ['minidone', 'Mini-Shop', 'Fertig, ohne die Website zu verlassen', 'Die ganze Bestellung samt Zahlungsangaben bleibt im Kasten.'],
];
const DEVICES = { desktop: { width: 1280, height: 860, scale: 2 }, mobile: { width: 390, height: 844, scale: 3 } };

const browser = await chromium.launch();
const problems = [];

async function shoot(file, query, { width, height, scale }) {
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: scale });
  page.on('pageerror', (e) => problems.push(`${file}: ${e.message}`));
  await page.goto(`${SOURCE}?${query}`);
  await page.evaluate(() => document.fonts.ready);
  const wide = await page.evaluate(() => document.documentElement.scrollWidth);
  if (wide > width) problems.push(`${file}: ${wide}px wide on a ${width}px screen`);
  await page.screenshot({ path: `${OUT}/raw/${file}.jpg`, type: 'jpeg', quality: 90 });
  await page.close();
}

for (const [screen] of PAGES)
  for (const theme of ['light', 'dark'])
    for (const [device, size] of Object.entries(DEVICES))
      await shoot(`${screen}-${device}-${theme}`, `screen=${screen}&theme=${theme}`, size);
for (const theme of ['light', 'dark'])
  await shoot(`colors-${theme}`, `screen=colors&theme=${theme}`, { width: 1100, height: 600, scale: 2 });

const img = (name, width) => `<img src="raw/${name}.jpg" style="width:${width}mm">`;
const head = (kicker, title, check) => `<div class="kicker">${kicker}</div><h1>${title}</h1><p class="check"><b>Hier prüfen:</b> ${check}</p>`;
const screenPages = PAGES.map(([screen, area, title, check]) => `<section>${head(`${area} · Entwurf mit Beispieldaten`, title, check)}
  <div class="row">${['light', 'dark'].map((t) => `<figure>${img(`${screen}-desktop-${t}`, 134)}<figcaption>Rechner, ${t === 'light' ? 'hell' : 'dunkel'}</figcaption></figure>`).join('')}</div>
  <div class="row phones">${['light', 'dark'].map((t) => `<figure>${img(`${screen}-mobile-${t}`, 40)}<figcaption>Handy, ${t === 'light' ? 'hell' : 'dunkel'}</figcaption></figure>`).join('')}</div></section>`).join('');
const colorPage = `<section>${head('Deine Wahl', 'Welche Hauptfarbe: Rot, Senfgelb oder Grün?', 'Farbe und Zeichen (abgerissene Karte mit B), auch ganz klein, oben hell, unten dunkel. Alle anderen Bilder sind in Rot gezeigt.')}
  <figure>${img('colors-light', 160)}</figure><figure style="margin-top:3mm">${img('colors-dark', 160)}</figure></section>`;
// Optional first page with the concept summary; its text is kept outside the repository.
const intro = process.env.INTRO ? readFileSync(process.env.INTRO, 'utf8') : '';

const html = `<!doctype html><html lang="de"><meta charset="utf-8"><style>
  @page{size:297mm 210mm;margin:0}
  body{margin:0;font-family:"Helvetica Neue",Arial,sans-serif;color:#1d1d1f}
  section{width:297mm;height:209.5mm;padding:9mm 12mm;box-sizing:border-box;break-after:page;overflow:hidden}
  section:last-child{break-after:auto}
  .kicker{font-size:10pt;color:#55555c}h1{font-size:18pt;margin:1mm 0}.check{font-size:11pt;margin:0 0 3mm}
  .row{display:flex;gap:5mm;justify-content:center;margin-bottom:3mm}figure{margin:0;text-align:center}
  img{display:block;margin:0 auto;border:.3mm solid #b8b8c0;border-radius:2mm}figcaption{font-size:9pt;color:#55555c;margin-top:1mm}
  .phones img{border-radius:4mm}
</style>${intro}${colorPage}${screenPages}</html>`;
writeFileSync(`${OUT}/concept.html`, html);
const page = await browser.newPage();
await page.goto(`file://${new URL(`${OUT}/concept.html`, `file://${process.cwd()}/`).pathname}`);
await page.pdf({ path: `${OUT}/concept.pdf`, preferCSSPageSize: true, printBackground: true });
await browser.close();
execFileSync('pdftoppm', ['-r', '170', '-png', `${OUT}/concept.pdf`, `${OUT}/page`]);
if (problems.length) {
  console.error(problems.join('\n'));
  process.exit(1);
}
console.log(`${PAGES.length * 4 + 2} screenshots, PDF and page images in ${OUT}`);

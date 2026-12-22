// Browser end to end: first person sets a password, signs in, sees a healthy service and uses every page.
// Env: BASE_URL, ADMIN_LINK, SHOTS (folder for screenshots), PLAYWRIGHT_DIR (folder with node_modules/playwright).
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';
import { mkdirSync } from 'node:fs';

const require = createRequire(`${process.env.PLAYWRIGHT_DIR}/package.json`);
const { chromium } = require('playwright');
const { BASE_URL, ADMIN_LINK, SHOTS } = process.env;
const PASSWORD = 'browser-password-1';
const VIEWS = [
  { name: 'desktop', viewport: { width: 1280, height: 860 } },
  { name: 'mobile', viewport: { width: 390, height: 844 } },
];
mkdirSync(SHOTS, { recursive: true });

// German date fields, as people see them.
const browser = await chromium.launch();
const problems = [];

async function open(view, scheme) {
  const context = await browser.newContext({ viewport: view.viewport, colorScheme: scheme, locale: 'de-DE' });
  const page = await context.newPage();
  page.on('pageerror', (e) => problems.push(e.message));
  page.on('console', (m) => {
    // Rejected requests (401 before sign-in) are expected; script and policy errors are not.
    if (m.type() === 'error' && !m.text().startsWith('Failed to load resource')) problems.push(m.text());
  });
  return page;
}

const shot = async (page, name) => {
  await page.evaluate(() => document.fonts.ready);
  const width = await page.evaluate(() => [document.documentElement.scrollWidth, window.innerWidth]);
  assert.ok(width[0] <= width[1], `${name}: horizontal scrolling (${width[0]} > ${width[1]})`);
  const invisible = await page.evaluate(() =>
    [...document.querySelectorAll('a, button')]
      .filter((e) => e.offsetParent && e.textContent.trim())
      .filter((e) => getComputedStyle(e).color === getComputedStyle(e).backgroundColor)
      .map((e) => e.textContent.trim()),
  );
  assert.deepEqual(invisible, [], `${name}: text in the same colour as its background`);
  await page.screenshot({ path: `${SHOTS}/${name}.png`, animations: 'disabled' });
};

async function go(page, view, title) {
  if (view.name === 'mobile' && !['Übersicht', 'Veranstaltungen'].includes(title))
    await page.getByRole('button', { name: 'Mehr' }).click();
  await page.getByRole('navigation').getByRole('link', { name: title }).click();
  await page.getByRole('heading', { level: 1, name: title }).waitFor();
}

async function signIn(page) {
  await page.goto(BASE_URL);
  await page.getByLabel('E-Mail-Adresse').fill('admin@example.test');
  await page.getByLabel('Passwort', { exact: true }).fill(PASSWORD);
  await page.getByRole('button', { name: 'Anmelden', exact: true }).click();
  await page.getByText('Alles in Ordnung').waitFor();
}

// First run: the link from the server, password, sign-in, empty interface.
let page = await open(VIEWS[0], 'light');
await page.goto(ADMIN_LINK);
await page.getByLabel('Neues Passwort').fill(PASSWORD);
await page.getByLabel('Noch einmal').fill('something else 1');
await page.getByRole('button', { name: 'Passwort speichern' }).click();
await page.getByText('verschieden').waitFor();
await page.getByLabel('Noch einmal').fill(PASSWORD);
await shot(page, 'set-password-desktop-light');
await page.getByRole('button', { name: 'Passwort speichern' }).click();
await page.getByRole('button', { name: 'Zur Anmeldung' }).click();
await page.getByLabel('E-Mail-Adresse').fill('admin@example.test');
await page.getByLabel('Passwort', { exact: true }).fill('wrong password');
await page.getByRole('button', { name: 'Anmelden', exact: true }).click();
await page.getByText('stimmen nicht').waitFor();
await shot(page, 'login-error-desktop-light');
await signIn(page);

// Groups and people: create, edit, block, delete, hand over the link.
const desktop = VIEWS[0];
await go(page, desktop, 'Gruppen');
await page.getByRole('button', { name: 'Neue Gruppe' }).click();
await page.getByLabel('Name').fill('Einlass');
await page.getByRole('button', { name: 'Speichern' }).click();
await page.getByRole('heading', { name: 'Einlass' }).waitFor();
await go(page, desktop, 'Personen');
await page.getByRole('button', { name: 'Person einladen' }).click();
await page.getByRole('button', { name: 'Einladen', exact: true }).click();
await page.getByRole('dialog').getByText('E-Mail-Adresse sieht nicht richtig aus').waitFor();
await page.getByLabel('Name').fill('Sam Beispiel');
await page.getByLabel('E-Mail-Adresse').fill('sam@example.test');
await page.getByLabel('Einlass').click();
await page.getByRole('button', { name: 'Einladen', exact: true }).click();
const link = await page.getByRole('textbox', { name: 'Link zum Festlegen des Passworts' }).inputValue();
assert.match(link, /\/#\/set-password\//);
const dialogColour = await page.getByRole('dialog', { name: 'Link zum Festlegen des Passworts' }).evaluate((e) => getComputedStyle(e).backgroundColor);
assert.notEqual(dialogColour, 'rgba(0, 0, 0, 0)', 'dialog has no background');
await page.getByRole('dialog', { name: 'Person einladen' }).waitFor({ state: 'detached' });
await shot(page, 'invite-link-desktop-light');
await page.getByRole('button', { name: 'Fertig' }).click();
await page.getByText('Eingeladen, noch kein Passwort').waitFor();

await go(page, desktop, 'Assistent');
await page.getByRole('button', { name: 'Zugang erstellen' }).click();
await page.getByLabel('Wofür?').fill('Laptop');
await page.getByRole('button', { name: 'Erstellen', exact: true }).click();
assert.match(await page.getByRole('textbox', { name: 'Ihr Schlüssel' }).inputValue(), /^bx_/);
await page.getByRole('button', { name: 'Fertig' }).click();
await page.getByText('Noch nie benutzt').waitFor();

await go(page, desktop, 'Einstellungen');
await page.getByLabel('Name des Systems').fill('Kartenbüro');
await page.getByRole('button', { name: 'Speichern' }).click();
await page.getByText('Gespeichert.').waitFor();
assert.equal(await page.title(), 'Kartenbüro');
await page.getByLabel('Name des Systems').fill('Bestix');
await page.getByRole('button', { name: 'Speichern' }).click();
await page.getByText('Gespeichert.').waitFor();

// Passkeys: the browser's own virtual authenticator stands for the fingerprint sensor.
const cdp = await page.context().newCDPSession(page);
await cdp.send('WebAuthn.enable');
await cdp.send('WebAuthn.addVirtualAuthenticator', {
  options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true },
});
await go(page, desktop, 'Mein Konto');
await page.getByText('Noch kein Passkey.').waitFor();
await shot(page, 'passkey-empty-desktop-light');
await page.getByRole('button', { name: 'Passkey hinzufügen' }).click();
await page.getByLabel('Name, um ihn wiederzuerkennen').fill('Büro-Rechner');
await page.getByLabel('Ihr Passwort').fill('wrong password');
await page.getByRole('button', { name: 'Weiter' }).click();
await page.getByRole('dialog').getByText('Passwort stimmt nicht').waitFor();
await shot(page, 'passkey-error-desktop-light');
const size = page.viewportSize();
await page.setViewportSize({ width: 390, height: 844 });
await shot(page, 'passkey-error-mobile-light');
await page.setViewportSize(size);
await page.getByLabel('Ihr Passwort').fill(PASSWORD);
await page.getByRole('button', { name: 'Weiter' }).click();
await page.getByText('Passkey gespeichert.').waitFor();
await page.getByRole('dialog').waitFor({ state: 'detached' });
await shot(page, 'passkey-added-desktop-light');
await page.getByRole('button', { name: 'Abmelden' }).click();
await page.getByRole('button', { name: 'Mit Passkey anmelden' }).click();
await page.getByRole('heading', { level: 1, name: 'Mein Konto' }).or(page.getByText('Alles in Ordnung')).first().waitFor();
await go(page, desktop, 'Mein Konto');
await page.getByText('zuletzt benutzt').waitFor();
await page.getByRole('button', { name: 'Passkey „Büro-Rechner“ entfernen' }).click();
await shot(page, 'passkey-remove-desktop-light');
await page.getByRole('button', { name: 'Passkey entfernen', exact: true }).click();
await page.getByText('Noch kein Passkey.').waitFor();
await page.getByRole('button', { name: 'Passkey hinzufügen' }).click();
await page.getByLabel('Name, um ihn wiederzuerkennen').fill('Mein Telefon');
await page.getByLabel('Ihr Passwort').fill(PASSWORD);
await page.getByRole('button', { name: 'Weiter' }).click();
await page.getByText('Passkey gespeichert.').waitFor();

// Events: empty list, a draft with its mistakes, publishing, and the saved event in the list.
await go(page, desktop, 'Veranstaltungen');
await page.getByText('Noch keine Veranstaltung').waitFor();
await shot(page, 'events-empty-desktop-light');
await page.getByRole('link', { name: 'Neue Veranstaltung' }).click();
await page.getByRole('button', { name: 'Veröffentlichen' }).click();
await page.getByRole('alert').getByText('Preis').waitFor();
await page.getByLabel('Preis in Euro').fill('129');
await page.getByRole('button', { name: 'Als Entwurf speichern' }).click();
await page.getByRole('alert').getByText('einen Namen').waitFor();
await shot(page, 'event-error-desktop-light');
await page.getByLabel('Name', { exact: true }).fill('Fachtag Herbst 2027');
await page.getByLabel('Datum und Uhrzeit').fill('2027-09-18T09:00');
await page.getByLabel('Ort', { exact: true }).fill('Stadthalle Beispielstadt');
await page.getByLabel('Plätze').fill('100');
await page.getByRole('button', { name: 'Als Entwurf speichern' }).click();
await page.getByText('Als Entwurf gespeichert.').waitFor();
await shot(page, 'event-new-desktop-light');
await go(page, desktop, 'Veranstaltungen');
await page.getByText('Entwurf').waitFor();
await page.getByRole('link', { name: /Fachtag Herbst 2027/ }).click();
assert.equal(await page.getByLabel('Ort', { exact: true }).inputValue(), 'Stadthalle Beispielstadt');
await page.getByRole('button', { name: 'Veröffentlichen' }).click();
await page.getByRole('button', { name: 'Jetzt veröffentlichen' }).click();
await page.getByText('ist veröffentlicht.').waitFor();
await page.getByText('0 von 100 Karten').waitFor();
await shot(page, 'events-list-desktop-light');
await page.reload();
await page.getByText('Veröffentlicht', { exact: true }).waitFor();

// Someone without rights sees no management and gets an explanation on a direct link.
const guest = await open(VIEWS[1], 'light');
await guest.goto(link);
await guest.getByLabel('Neues Passwort').fill(PASSWORD);
await guest.getByLabel('Noch einmal').fill(PASSWORD);
await guest.getByRole('button', { name: 'Passwort speichern' }).click();
await guest.getByRole('button', { name: 'Zur Anmeldung' }).click();
await guest.getByLabel('E-Mail-Adresse').fill('sam@example.test');
await guest.getByLabel('Passwort', { exact: true }).fill(PASSWORD);
await guest.getByRole('button', { name: 'Anmelden', exact: true }).click();
await guest.getByText('Alles in Ordnung').waitFor();
assert.equal(await guest.getByRole('button', { name: 'Personen einladen' }).count(), 0);
await guest.goto(`${BASE_URL}/#/people`);
await guest.getByText('nicht freigeschaltet').waitFor();
await shot(guest, 'no-rights-mobile-light');

// Chosen colour scheme wins over the device and survives a reload.
await go(page, desktop, 'Mein Konto');
await page.getByRole('button', { name: 'Dunkel' }).click();
await page.reload();
await page.getByRole('heading', { level: 1, name: 'Mein Konto' }).waitFor();
assert.ok(await page.evaluate(() => document.documentElement.classList.contains('dark')));
await page.getByRole('button', { name: 'Wie das Gerät' }).click();
await page.getByRole('button', { name: 'Abmelden' }).click();
await page.getByRole('heading', { name: 'Anmelden', exact: true }).waitFor();

// The list of events: placeholders while loading, a reason and a retry when it fails.
await signIn(page);
let answer;
const waiting = new Promise((resolve) => (answer = resolve));
await page.route('**/api/events?*', async (r) => {
  await waiting;
  await r.continue();
});
await go(page, desktop, 'Veranstaltungen');
await page.locator('[data-slot="skeleton"]').first().waitFor();
await shot(page, 'events-loading-desktop-light');
answer();
await page.getByText('Fachtag Herbst 2027').waitFor();
await page.unroute('**/api/events?*');
await page.route('**/api/events?*', (r) => r.abort());
await go(page, desktop, 'Übersicht');
await go(page, desktop, 'Veranstaltungen');
await page.getByText('Keine Verbindung zum Server').waitFor();
await shot(page, 'events-load-error-desktop-light');
await page.unroute('**/api/events?*');
await page.getByRole('button', { name: 'Erneut versuchen' }).click();
await page.getByText('Fachtag Herbst 2027').waitFor();
await go(page, desktop, 'Mein Konto');
await page.getByRole('button', { name: 'Abmelden' }).click();
await page.getByRole('heading', { name: 'Anmelden', exact: true }).waitFor();

// A failed check never leaves the earlier "all fine" standing.
await signIn(page);
await page.route('**/api/status', (r) => r.fulfill({ status: 503, json: { error: 'Die Datenbank antwortet nicht.' } }));
await page.getByRole('button', { name: 'Neu prüfen' }).click();
await page.getByText('Die Datenbank antwortet nicht.').waitFor();
assert.equal(await page.getByText('Alles in Ordnung').count(), 0, 'stale health report next to the error');
await page.unroute('**/api/status');
await page.getByRole('button', { name: 'Erneut versuchen' }).click();
await page.getByText('Alles in Ordnung').waitFor();
await go(page, desktop, 'Mein Konto');
await page.getByRole('button', { name: 'Abmelden' }).click();
await page.getByRole('heading', { name: 'Anmelden', exact: true }).waitFor();

// Loading errors are explained and can be retried.
await signIn(page);
await page.route('**/api/users', (r) => r.abort());
await go(page, desktop, 'Personen');
await page.getByText('Keine Verbindung zum Server').waitFor();
await shot(page, 'load-error-desktop-light');
await page.unroute('**/api/users');
await page.getByRole('button', { name: 'Erneut versuchen' }).click();
await page.getByText('Sam Beispiel').waitFor();

// A slow answer shows placeholders in the shape of the list, with heading and menu already there.
await go(page, desktop, 'Übersicht');
let release;
const held = new Promise((resolve) => (release = resolve));
await page.route('**/api/users', async (r) => {
  await held;
  await r.continue();
});
await go(page, desktop, 'Personen');
await page.locator('[data-slot="skeleton"]').first().waitFor();
await shot(page, 'loading-desktop-light');
release();
await page.getByText('Sam Beispiel').waitFor();
await page.unroute('**/api/users');

// Screenshots of every page, light and dark, desktop and 390 px.
for (const view of VIEWS) {
  for (const scheme of ['light', 'dark']) {
    const p = await open(view, scheme);
    await p.goto(BASE_URL);
    await p.getByRole('heading', { name: 'Anmelden', exact: true }).waitFor();
    await shot(p, `login-${view.name}-${scheme}`);
    await signIn(p);
    await shot(p, `overview-${view.name}-${scheme}`);
    await go(p, view, 'Veranstaltungen');
    await p.getByText('0 von 100 Karten').waitFor();
    await shot(p, `events-${view.name}-${scheme}`);
    await p.getByRole('link', { name: 'Neue Veranstaltung' }).click();
    await p.getByLabel('Name', { exact: true }).fill('Austauschabend Praxis');
    await p.getByLabel('Datum und Uhrzeit').fill('2027-05-05T18:30');
    await p.getByLabel('Ort', { exact: true }).fill('Forum am Park');
    await p.getByLabel('Preis in Euro').fill('35');
    await p.getByLabel('Plätze').fill('40');
    await shot(p, `event-form-${view.name}-${scheme}`);
    // Scrolled to the end, the last button stays clear of the floating bar.
    await p.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
    const clear = await p.getByRole('button', { name: 'Veröffentlichen' }).evaluate((e) => {
      const r = e.getBoundingClientRect();
      return e.contains(document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
    });
    assert.ok(clear, `${view.name}: publish button hidden behind a floating bar`);
    await shot(p, `event-form-end-${view.name}-${scheme}`);
    for (const [title, file, ready] of [
      ['Personen', 'people', 'Sam Beispiel'],
      ['Gruppen', 'groups', 'Einlass'],
      ['Assistent', 'assistant', 'Noch nie benutzt'],
      ['Einstellungen', 'settings', 'Name des Systems'],
      ['Mein Konto', 'account', 'Passwort ändern'],
    ]) {
      await go(p, view, title);
      await p.getByText(ready).first().waitFor();
      await shot(p, `${file}-${view.name}-${scheme}`);
    }
    if (view.name === 'mobile') {
      await p.getByRole('button', { name: 'Mehr' }).click();
      await shot(p, `menu-mobile-${scheme}`);
    }
    await p.context().close();
  }
}

// Delete again: the full lifecycle is reachable in the interface.
await go(page, desktop, 'Gruppen');
await go(page, desktop, 'Personen');
await page.getByRole('button', { name: 'Löschen' }).click();
await page.getByRole('dialog', { name: 'Sam Beispiel löschen?' }).waitFor();
await shot(page, 'delete-confirm-desktop-light');
await page.getByRole('button', { name: 'Endgültig löschen' }).click();
await page.locator('main').getByRole('heading', { name: 'Sam Beispiel' }).waitFor({ state: 'detached' });

await browser.close();
assert.deepEqual(problems, []);
console.log('browser e2e: ok');

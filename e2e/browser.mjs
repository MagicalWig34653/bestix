// Browser end to end: first person sets a password, signs in, sees a healthy service and uses every page.
// Env: BASE_URL, ADMIN_LINK, SHOTS (folder for screenshots), PLAYWRIGHT_DIR (folder with node_modules/playwright).
import { createRequire } from 'node:module';
import assert from 'node:assert/strict';
import { mkdirSync, readFileSync } from 'node:fs';
import { execFileSync } from 'node:child_process';
import { checkMotion } from './motion.mjs';
import { mailServer } from './mail-server.mjs';

const require = createRequire(`${process.env.PLAYWRIGHT_DIR}/package.json`);
const { chromium } = require('playwright');
const { BASE_URL, ADMIN_LINK, SHOTS, SMTP_PORT } = process.env;
const mails = mailServer(Number(SMTP_PORT));
const PASSWORD = 'browser-password-1';
const VIEWS = [
  { name: 'desktop', viewport: { width: 1280, height: 860 } },
  { name: 'tablet', viewport: { width: 820, height: 1180 } },
  { name: 'mobile', viewport: { width: 390, height: 844 } },
];
const PHONE = VIEWS[2];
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

async function largeText(page, on = true) {
  await page.evaluate((size) => (document.documentElement.style.fontSize = size), on ? '200%' : '');
  // Buttons ease into their new size; measured only once they are there.
  await page.waitForFunction(() => !document.getAnimations().some((a) => a instanceof CSSTransition));
}

/** Text that leaves the ticket half, button or card it stands on or the screen, and short words broken in two there. */
const spilled = (page) =>
  page.evaluate(() => {
    const out = [];
    const walker = document.createTreeWalker(document.querySelector('main'), NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const text = node.textContent.trim();
      const element = node.parentElement;
      if (!text || element.closest('.sr-only, svg') || !element.checkVisibility()) continue;
      const frame = element.closest('.ts, .tm, [data-slot="button"], [data-slot="card"]')?.getBoundingClientRect();
      const range = document.createRange();
      range.selectNodeContents(node);
      const lines = [...range.getClientRects()].filter((r) => r.width > 1);
      const outside = lines.some((r) => r.left < Math.max(0, frame?.left ?? 0) - 1 || r.right > Math.min(innerWidth, frame?.right ?? innerWidth) + 1);
      // Where the text hyphenates, a word on two lines is set properly and not broken.
      const broken = getComputedStyle(element).hyphens !== 'auto' && !/\s/.test(text) && text.length <= 14 && new Set(lines.map((r) => Math.round(r.top))).size > 1;
      if (outside || broken) out.push(text);
    }
    return out;
  });

/** At twice the text size nothing on the page is cut off. */
async function readableLarge(page, name) {
  await largeText(page);
  assert.deepEqual(await spilled(page), [], `${name}: cut off with large text`);
  await shot(page, name);
  await page.screenshot({ path: `${SHOTS}/${name}-full.png`, fullPage: true, animations: 'disabled' });
  await largeText(page, false);
}

/** Leaving by the menu with unsaved input asks first; the input is still there after „Abbrechen“. */
async function asksBeforeLeaving(page, field, name) {
  const written = await page.getByLabel(field, { exact: true }).inputValue();
  await page.getByRole('navigation').getByRole('link', { name: 'Übersicht' }).click();
  const question = page.getByRole('dialog').getByText('Eingaben verwerfen?');
  await question.waitFor();
  for (const [view, scheme] of [[VIEWS[0], 'light'], [PHONE, 'light'], [PHONE, 'dark']]) {
    await page.setViewportSize(view.viewport);
    await page.emulateMedia({ colorScheme: scheme });
    await page.waitForTimeout(400);
    await shot(page, `${name}-leave-${view.name}-${scheme}`);
  }
  await page.setViewportSize(VIEWS[0].viewport);
  await page.emulateMedia({ colorScheme: 'light' });
  await page.getByRole('dialog').getByRole('button', { name: 'Abbrechen' }).click();
  await question.waitFor({ state: 'detached' });
  assert.equal(await page.getByLabel(field, { exact: true }).inputValue(), written);
}

async function go(page, view, title) {
  if (view.name === 'mobile' && !['Übersicht', 'Veranstaltungen', 'Zahlungen'].includes(title))
    await page.getByRole('button', { name: 'Mehr' }).click();
  await page.getByRole('navigation').getByRole('link', { name: title, exact: true }).click();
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
await page.getByText('Passkeys oder verbundene Assistenten haben: Sie gelten danach nicht mehr').waitFor();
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
await page.getByText('Wer das Team verwaltet, kann Ihnen einen neuen Link geben.').waitFor();
await shot(page, 'login-error-desktop-light');
await signIn(page);

// The menu in its order; `behind` are the entries a phone shows only after "Mehr".
const menu = (p) => p.getByRole('navigation').getByRole('link').allInnerTexts().then((all) => all.map((t) => t.trim()));
assert.deepEqual(await menu(page), ['Übersicht', 'Veranstaltungen', 'Auswertungen', 'Zahlungen', 'Rechnungen', 'Kundengruppen', 'Mails', 'Dokumente', 'Team', 'Gruppen', 'Assistent', 'Einstellungen', 'Mein Konto']);

// Before there is any event, "Auswertungen" says what it will show.
for (const view of VIEWS) {
  for (const scheme of ['light', 'dark']) {
    const p = await open(view, scheme);
    await signIn(p);
    await go(p, view, 'Auswertungen');
    await p.getByRole('heading', { name: 'Noch nichts auszuwerten' }).waitFor();
    await shot(p, `reports-empty-${view.name}-${scheme}`);
    await p.context().close();
  }
}

// Groups and people: create, edit, block, delete, hand over the link.
const desktop = VIEWS[0];
await go(page, desktop, 'Gruppen');
await page.getByRole('button', { name: 'Neue Gruppe' }).click();
await page.getByLabel('Name').fill('Einlass');
await page.getByRole('button', { name: 'Speichern' }).click();
await page.getByRole('heading', { name: 'Einlass' }).waitFor();
await go(page, desktop, 'Team');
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

// The sign-in of assistants is shown on a tablet as well.
// Tablet last: its dark run really takes the connection away.
const SIGN_IN_VIEWS = [VIEWS[0], PHONE, VIEWS[1]];
// The standard way to connect one is adding the address: the page's main button copies it, a key is the fallback.
for (const view of SIGN_IN_VIEWS) {
  for (const scheme of ['light', 'dark']) {
    const p = await open(view, scheme);
    await p.context().grantPermissions(['clipboard-read', 'clipboard-write']);
    await signIn(p);
    await go(p, view, 'Assistent');
    await p.getByText('Noch ist kein Assistent verbunden.').waitFor();
    const copy = p.getByRole('button', { name: 'Adresse kopieren' });
    // Layout height: the box on screen is still scaled while the page fades in.
    assert.ok((await copy.evaluate((e) => e.offsetHeight)) >= 44, 'copy button too small');
    const fill = (l) => l.evaluate((e) => getComputedStyle(e).backgroundColor);
    assert.notEqual(await fill(copy), await fill(p.getByRole('button', { name: 'Schlüssel erstellen' })), 'both ways look alike');
    await shot(p, `assistant-empty-${view.name}-${scheme}`);
    await copy.click();
    await p.getByRole('button', { name: 'Adresse kopiert' }).waitFor();
    assert.match(await p.evaluate(() => navigator.clipboard.readText()), /\/mcp$/);
    await p.context().close();
  }
}
await go(page, desktop, 'Assistent');
await page.getByRole('button', { name: 'Schlüssel erstellen' }).click();
await page.getByLabel('Wofür?').fill('Laptop');
await page.getByLabel('Ihr Passwort').fill('wrong password');
await page.getByRole('button', { name: 'Erstellen', exact: true }).click();
await page.getByRole('dialog').getByText('Passwort stimmt nicht').waitFor();
await shot(page, 'assistant-password-error-desktop-light');
await page.getByLabel('Ihr Passwort').fill(PASSWORD);
await page.getByRole('button', { name: 'Erstellen', exact: true }).click();
assert.match(await page.getByRole('textbox', { name: 'Ihr Schlüssel' }).inputValue(), /^bx_/);
await page.getByRole('button', { name: 'Fertig' }).click();
await page.getByText('Noch nie benutzt').waitFor();

// An assistant connects by signing in: it registers, sends the browser here and gets its code back.
const CALLBACK = 'https://client.example.test/callback';
const VERIFIER = 'dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk';
const registered = await (
  await fetch(`${BASE_URL}/oauth/register`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ client_name: 'Claude Beispiel', redirect_uris: [CALLBACK] }),
  })
).json();
const authorizeUrl = `${BASE_URL}/oauth/authorize?${new URLSearchParams({
  response_type: 'code',
  client_id: registered.client_id,
  redirect_uri: CALLBACK,
  code_challenge: 'E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM',
  code_challenge_method: 'S256',
  state: 'browser',
})}`;
const atClient = (p) => p.context().route(`${CALLBACK}**`, (r) => r.fulfill({ contentType: 'text/html', body: 'ok' }));
let code = '';
for (const view of SIGN_IN_VIEWS) {
  for (const scheme of ['light', 'dark']) {
    const p = await open(view, scheme);
    await atClient(p);
    await p.goto(authorizeUrl);
    await p.getByText('Melden Sie sich an, um den Assistenten zu verbinden.').waitFor();
    await shot(p, `oauth-login-${view.name}-${scheme}`);
    await p.getByLabel('E-Mail-Adresse').fill('admin@example.test');
    await p.getByLabel('Passwort', { exact: true }).fill(PASSWORD);
    await p.getByRole('button', { name: 'Anmelden', exact: true }).click();
    await p.getByText('möchte in Ihrem Namen arbeiten').waitFor();
    await p.getByText('client.example.test').waitFor();
    await shot(p, `oauth-consent-${view.name}-${scheme}`);
    const home = await p.getByRole('link', { name: 'Zur Übersicht' }).boundingBox();
    assert.ok(home.height >= 44, `overview link is only ${home.height}px high`);
    const deny = view.name === 'mobile';
    await p.getByRole('button', { name: deny ? 'Ablehnen' : 'Erlauben' }).click();
    await p.waitForURL(`${CALLBACK}**`);
    const answer = new URL(p.url()).searchParams;
    assert.equal(answer.get('state'), 'browser');
    if (deny) assert.equal(answer.get('error'), 'access_denied');
    else code = answer.get('code');
    await p.context().close();
  }
  // A request nobody registered is explained, and the browser stays here.
  for (const scheme of ['light', 'dark']) {
    const p = await open(view, scheme);
    await p.goto(authorizeUrl.replace(registered.client_id, 'unknown'));
    await p.getByLabel('E-Mail-Adresse').fill('admin@example.test');
    await p.getByLabel('Passwort', { exact: true }).fill(PASSWORD);
    await p.getByRole('button', { name: 'Anmelden', exact: true }).click();
    await p.getByText('keinem bekannten Assistenten').waitFor();
    assert.ok(p.url().startsWith(BASE_URL));
    assert.equal(await p.getByRole('button', { name: 'Erneut versuchen' }).count(), 0);
    await shot(p, `oauth-unknown-${view.name}-${scheme}`);
    await p.context().close();
  }
}
const tokens = await (
  await fetch(`${BASE_URL}/oauth/token`, {
    method: 'POST',
    body: new URLSearchParams({ grant_type: 'authorization_code', client_id: registered.client_id, code, redirect_uri: CALLBACK, code_verifier: VERIFIER }),
  })
).json();
assert.match(tokens.access_token, /^bxa_/);
for (const view of SIGN_IN_VIEWS) {
  for (const scheme of ['light', 'dark']) {
    const p = await open(view, scheme);
    await signIn(p);
    await go(p, view, 'Assistent');
    await p.getByText('Mit Anmeldung verbunden').waitFor();
    await shot(p, `assistant-connected-${view.name}-${scheme}`);
    await p.getByRole('listitem').filter({ hasText: 'Claude Beispiel' }).getByRole('button', { name: 'Entziehen' }).click();
    await p.getByText('fügen Sie ihn im Assistenten erneut hinzu').waitFor();
    await shot(p, `assistant-revoke-${view.name}-${scheme}`);
    if (view.name === 'tablet' && scheme === 'dark') {
      await p.getByRole('button', { name: 'Zugang entziehen' }).click();
      await p.getByRole('heading', { name: 'Claude Beispiel', exact: true }).waitFor({ state: 'detached' });
    }
    await p.context().close();
  }
}
const refused = await fetch(`${BASE_URL}/mcp`, {
  method: 'POST',
  headers: { authorization: `Bearer ${tokens.access_token}`, 'content-type': 'application/json' },
  body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'ping' }),
});
assert.equal(refused.status, 401);
await page.reload();
await page.getByText('Noch nie benutzt').waitFor();

await go(page, desktop, 'Einstellungen');
await page.getByLabel('Name des Systems').fill('Kartenbüro');
await page.getByRole('button', { name: 'Speichern', exact: true }).click();
await page.getByText('Gespeichert.', { exact: true }).waitFor();
assert.equal(await page.title(), 'Kartenbüro');
await page.getByLabel('Name des Systems').fill('Bestix');
await page.getByRole('button', { name: 'Speichern', exact: true }).click();
// The notice of the first save is still there; the title shows that this one is through.
await page.waitForFunction(() => document.title === 'Bestix');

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
// The field that is missing something is marked and holds the focus.
await page.waitForFunction(() => document.activeElement?.getAttribute('aria-invalid') === 'true');
assert.equal(await page.getByLabel('Preis in Euro').getAttribute('aria-invalid'), 'true');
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
// The event's ticket: paper and punch are chosen here and survive a reload.
await page.locator('label.choice', { hasText: 'Rosa' }).click();
await page.locator('label.choice', { hasText: 'Herz' }).click();
await page.locator('[data-ticket][data-paper="rose"] [data-shape="heart"]').filter({ visible: true }).waitFor();
await page.getByRole('button', { name: 'Als Entwurf speichern' }).click();
await page.getByText('Als Entwurf gespeichert.').waitFor();
await shot(page, 'event-new-desktop-light');
await page.getByText('Weitere Einstellungen').click();
assert.equal(await page.getByLabel('Höchstmenge je Bestellung').inputValue(), '10');
await page.getByLabel('Höchstmenge je Bestellung').scrollIntoViewIfNeeded();
await shot(page, 'event-limit-desktop-light');
await go(page, desktop, 'Veranstaltungen');
await page.getByText('Entwurf', { exact: true }).waitFor();
await page.getByText('nicht im Verkauf').waitFor();
// A draft is not holed yet.
await page.locator('[data-ticket][data-paper="rose"] [data-punch="open"]').waitFor();
// The headings are set in Besley, served by the application itself.
assert.ok(await page.evaluate(async () => (await document.fonts.load('800 20px Besley')).length > 0), 'Besley is loaded');
await page.getByRole('link', { name: /Fachtag Herbst 2027/ }).click();
assert.equal(await page.getByLabel('Ort', { exact: true }).inputValue(), 'Stadthalle Beispielstadt');
await page.getByRole('button', { name: 'Veröffentlichen' }).click();
await page.getByRole('button', { name: 'Jetzt veröffentlichen' }).click();
await page.getByText('ist veröffentlicht.').waitFor();
await page.locator('[data-ticket][data-paper="rose"] [data-punch="holed"]').waitFor();
await page.getByText('von 100 Karten').waitFor();
await shot(page, 'events-list-desktop-light');
await page.reload();
await page.getByText('Veröffentlicht', { exact: true }).waitFor();
// A published event shows its card once, in the preview; no empty box.
await page.getByRole('link', { name: /Fachtag Herbst 2027/ }).click();
await page.getByText('Vorschau', { exact: true }).waitFor();
// What cannot be changed any more is still there to be read, not faded out.
assert.equal(await page.getByLabel('Ort', { exact: true }).evaluate((e) => getComputedStyle(e).opacity), '1', 'locked field is faded');
assert.equal(await page.getByRole('heading', { name: 'Ihre Eintrittskarte' }).isVisible(), false);
await go(page, desktop, 'Veranstaltungen');
// The notch must not cut off the focus ring of the chosen area.
await page.locator('.nav-notch[aria-current="page"]').focus();
await page.keyboard.press('Shift+Tab');
await page.keyboard.press('Tab');
assert.equal(await page.locator('.nav-notch[aria-current="page"]').evaluate((e) => getComputedStyle(e).maskImage), 'none');

// One designer for invoice, ticket and certificate: the drawn sample follows what is typed.
await go(page, desktop, 'Dokumente');
const sheet = page.getByRole('img', { name: /^Muster/ });
await sheet.getByText('Fachtag Herbst 2027').first().waitFor();
await sheet.getByText('Mit der Banking-App scannen').waitFor();
await page.getByLabel('Text über den Positionen').fill('Danke, {name}, für Ihre Bestellung.');
await sheet.getByText('Danke, Robin Muster, für Ihre Bestellung.').waitFor();
await page.getByText('Noch nicht gespeichert.').waitFor();
await page.getByRole('button', { name: 'Speichern', exact: true }).click();
await page.getByText('Rechnung gespeichert.').waitFor();
await shot(page, 'documents-invoice-desktop-light');
await page.getByRole('button', { name: 'Karte', exact: true }).click();
await page.getByLabel('A4 zum Falten').waitFor();
await sheet.getByText('Gut zu wissen').waitFor();
assert.equal(await sheet.getAttribute('viewBox'), '0 0 595 842');
await shot(page, 'documents-ticket-fold-desktop-light');
await page.getByLabel('Kleines Format (A6)').check();
await page.locator('svg[viewBox="0 0 297.5 420"]').waitFor();
// An own font is uploaded, chosen and drawn.
await page.locator('input[type="file"]').setInputFiles({ name: 'kaputt.ttf', mimeType: 'font/ttf', buffer: Buffer.from('no font') });
await page.getByText('im Format TTF oder OTF').waitFor();
await page.locator('input[type="file"]').setInputFiles('src/fonts/LiberationSans-Bold.ttf');
await page.locator('svg[aria-label^="Muster"] text[font-family^="bx-own-"]').first().waitFor();
assert.equal(await page.getByLabel('Schrift', { exact: true }).locator('option:checked').innerText(), 'LiberationSans-Bold');
// A colour that would not be seen on paper is refused at its field; the last good sample stays.
await page.getByLabel('Farbe der Überschriften').fill('#ffffee');
await page.getByText('auf weißem Papier zu hell').waitFor();
assert.ok(await sheet.isVisible());
await page.getByLabel('Farbe der Überschriften').fill('#8a2b52');
await page.getByText('auf weißem Papier zu hell').waitFor({ state: 'detached' });
await page.getByRole('button', { name: 'Speichern', exact: true }).click();
await page.getByText('Karte gespeichert.').waitFor();
await shot(page, 'documents-ticket-desktop-light');
const loading = page.waitForEvent('download');
await page.getByRole('button', { name: 'Muster als PDF' }).click();
const file = await loading;
assert.equal(file.suggestedFilename(), 'Muster-Karte.pdf');
await file.saveAs(`${SHOTS}/Muster-Karte.pdf`);
// Saved means still there after loading again; a font in use is not removed.
await page.reload();
await page.getByRole('button', { name: 'Karte', exact: true }).click();
assert.ok(await page.getByLabel('Kleines Format (A6)').isChecked());
await page.getByRole('button', { name: 'Schrift entfernen' }).click();
await page.getByRole('dialog').getByRole('button', { name: 'Schrift entfernen' }).click();
await page.getByRole('dialog').getByText('wird noch verwendet für: Karte').waitFor();
await page.getByRole('dialog').getByRole('button', { name: 'Abbrechen' }).click();
await page.getByRole('button', { name: 'Bescheinigung', exact: true }).click();
await sheet.getByText('Teilnahmebescheinigung').waitFor();
await page.getByLabel('Unter der Unterschriftslinie').fill('Kim Muster, Veranstaltungsleitung');
await sheet.getByText('Kim Muster, Veranstaltungsleitung').waitFor();
await page.getByRole('button', { name: 'Speichern', exact: true }).click();
await page.getByText('Bescheinigung gespeichert.').waitFor();
await shot(page, 'documents-certificate-desktop-light');
await page.getByLabel('Unter der Unterschriftslinie').fill('Robin Muster');
// Also while another document is shown.
await page.getByRole('button', { name: 'Rechnung', exact: true }).click();
await page.getByText('Bescheinigung ist noch nicht gespeichert.').waitFor();
await page.getByRole('button', { name: 'Bescheinigung', exact: true }).click();
await asksBeforeLeaving(page, 'Unter der Unterschriftslinie', 'documents');
await page.getByLabel('Unter der Unterschriftslinie').fill('Kim Muster, Veranstaltungsleitung');
for (const [view, scheme] of [[VIEWS[0], 'light'], [VIEWS[0], 'dark'], [VIEWS[1], 'light'], [VIEWS[1], 'dark'], [PHONE, 'light'], [PHONE, 'dark']]) {
  const p = await open(view, scheme);
  await signIn(p);
  await go(p, view, 'Dokumente');
  for (const [kind, label] of [['invoice', 'Rechnung'], ['ticket', 'Karte'], ['certificate', 'Bescheinigung']]) {
    await p.getByRole('button', { name: label, exact: true }).click();
    await p.getByRole('img', { name: `Muster ${label}, Seite 1` }).waitFor();
    await shot(p, `documents-${kind}-${view.name}-${scheme}`);
    // On a phone the sample lies below the form.
    await p.getByRole('img', { name: `Muster ${label}, Seite 1` }).evaluate((e) => e.scrollIntoView({ block: 'center' }));
    await shot(p, `documents-${kind}-sample-${view.name}-${scheme}`);
  }
  // Choosing the kind that is already shown keeps its sample.
  await p.getByRole('button', { name: 'Bescheinigung', exact: true }).click();
  await p.waitForTimeout(600);
  assert.equal(await p.getByRole('img', { name: 'Muster Bescheinigung, Seite 1' }).count(), 1);
  // While the sample is drawn, a sheet stands in for it.
  let drawn;
  const drawing = new Promise((resolve) => (drawn = resolve));
  await go(p, view, 'Übersicht');
  await p.route('**/documents/*/preview', async (r) => {
    await drawing;
    await r.continue();
  });
  await go(p, view, 'Dokumente');
  const waiting = p.getByRole('region', { name: 'Muster' }).locator('[data-slot="skeleton"]').first();
  await waiting.waitFor();
  await waiting.evaluate((e) => e.scrollIntoView({ block: 'center' }));
  await shot(p, `documents-preview-loading-${view.name}-${scheme}`);
  drawn();
  await p.getByRole('img', { name: 'Muster Rechnung, Seite 1' }).waitFor();
  await p.unroute('**/documents/*/preview');
  // Loading and no connection.
  let release;
  const held = new Promise((resolve) => (release = resolve));
  await go(p, view, 'Übersicht');
  await p.route('**/api/organizers/1/documents', async (r) => {
    await held;
    await r.continue();
  });
  await go(p, view, 'Dokumente');
  await p.locator('main [data-slot="skeleton"]').first().waitFor();
  await shot(p, `documents-loading-${view.name}-${scheme}`);
  release();
  await p.getByRole('img', { name: 'Muster Rechnung, Seite 1' }).waitFor();
  await p.unroute('**/api/organizers/1/documents');
  await go(p, view, 'Übersicht');
  await p.route('**/api/organizers/1/documents', (r) => r.abort());
  await go(p, view, 'Dokumente');
  await p.getByText('Keine Verbindung zum Server').waitFor();
  await shot(p, `documents-load-error-${view.name}-${scheme}`);
  await p.unroute('**/api/organizers/1/documents');
  await p.getByRole('button', { name: 'Erneut versuchen' }).click();
  await p.getByRole('img', { name: 'Muster Rechnung, Seite 1' }).waitFor();
  if (view === PHONE) await readableLarge(p, `documents-large-text-${view.name}-${scheme}`);
  await p.context().close();
}

// Someone without rights sees no management and gets an explanation on a direct link.
const guest = await open(PHONE, 'light');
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
// Sam has no right and works for no organizer: the bar, then what "Mehr" opens.
assert.deepEqual(await menu(guest), ['Übersicht']);
await guest.getByRole('button', { name: 'Mehr' }).click();
assert.deepEqual(await menu(guest), ['Assistent', 'Mein Konto', 'Übersicht']);
await guest.keyboard.press('Escape');
const blocked = guest.getByText('Diese Seite ist für Sie nicht freigeschaltet');
// From the overview every time: the notice leaves with a motion and must not answer for the next address.
const toOverview = async () => {
  await guest.goto(`${BASE_URL}/#/`);
  await guest.getByText('Alles in Ordnung').waitFor();
  await blocked.waitFor({ state: 'detached' });
};
for (const route of ['events', 'events/new', 'events/1', 'mails', 'documents', 'groups', 'settings', 'people', 'payments', 'invoices']) {
  await toOverview();
  await guest.goto(`${BASE_URL}/#/${route}`);
  await blocked.waitFor();
  if (route === 'mails') await shot(guest, 'mails-no-rights-mobile-light');
}
assert.ok((await guest.getByRole('link', { name: 'Zur Übersicht' }).boundingBox()).height >= 28, 'the way back is too small to tap');
await shot(guest, 'no-rights-mobile-light');
await guest.emulateMedia({ colorScheme: 'dark' });
await shot(guest, 'no-rights-mobile-dark');
await guest.emulateMedia({ colorScheme: 'light' });
for (const [route, title] of [['assistant', 'Assistent'], ['account', 'Mein Konto']]) {
  await toOverview();
  await guest.goto(`${BASE_URL}/#/${route}`);
  await guest.getByRole('heading', { level: 1, name: title }).waitFor();
  assert.equal(await blocked.count(), 0, `${route} is open to everyone`);
}
// An address nobody knows shows the overview.
await guest.goto(`${BASE_URL}/#/nowhere`);
await guest.getByText('Alles in Ordnung').waitFor();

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
await page.locator('[data-ticket] [data-slot="skeleton"]').first().waitFor();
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
await go(page, desktop, 'Team');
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
await go(page, desktop, 'Team');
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
    await p.getByText('von 100 Karten').waitFor();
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
    // Leaving the filled form asks first.
    await p.getByRole('link', { name: 'Alle Veranstaltungen' }).click();
    await p.getByRole('button', { name: 'Verwerfen' }).click();
    await p.getByRole('heading', { level: 1, name: 'Veranstaltungen' }).waitFor();
    for (const [title, file, ready] of [
      ['Zahlungen', 'payments-empty', 'Noch keine Zahlungen'],
      ['Rechnungen', 'invoices-empty', 'Noch keine Rechnung'],
      ['Team', 'people', 'Sam Beispiel'],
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

// The shop: set up in the settings, then a guest orders on the organizer's own domain.
const port = new URL(BASE_URL).port;
const SHOP = `http://shop.localhost:${port}`;
await go(page, desktop, 'Einstellungen');
await page.getByLabel('Veranstalter', { exact: true }).fill('Akademie Beispielstadt');
await page.getByRole('button', { name: 'Speichern', exact: true }).click();
await page.getByText('Gespeichert.', { exact: true }).waitFor();
await page.getByText('Bezahlte Karten können noch nicht bestellt werden').waitFor();
await page.getByText('Im Shop fehlen die Links zum Impressum und zur Datenschutzerklärung').waitFor();
await shot(page, 'shop-settings-empty-desktop-light');
await page.evaluate(() => window.scrollTo(0, 0));
await page.screenshot({ path: `${SHOTS}/shop-settings-empty-full-desktop-light.png`, fullPage: true });
assert.equal(await page.locator('main button[type="submit"]').count(), 1, 'one save button for the page');
// Publishing without the invoice data says what buyers will not be able to do.
await go(page, desktop, 'Veranstaltungen');
await page.getByRole('link', { name: 'Neue Veranstaltung' }).click();
await page.getByLabel('Name', { exact: true }).fill('Infoabend');
await page.getByLabel('Datum und Uhrzeit').fill('2027-04-07T18:00');
await page.getByLabel('Ort', { exact: true }).fill('Forum am Park');
await page.getByLabel('Preis in Euro').fill('20');
await page.getByRole('button', { name: 'Veröffentlichen' }).click();
await page.getByRole('dialog').getByText('Bezahlte Karten können noch nicht bestellt werden').waitFor();
await shot(page, 'publish-warning-desktop-light');
await page.getByRole('button', { name: 'Abbrechen' }).click();
// The event is not saved: leaving for another page asks first.
await page.getByRole('navigation').getByRole('link', { name: 'Einstellungen' }).click();
await page.getByRole('button', { name: 'Verwerfen' }).click();
await page.getByRole('heading', { level: 1, name: 'Einstellungen' }).waitFor();
const save = (p) => p.getByRole('button', { name: 'Speichern', exact: true }).click();
/** The sentence stands at the field, the field has the focus and is marked. */
async function atField(p, id, sentence) {
  await p.locator(`#${id}-error`).getByText(sentence).waitFor();
  const field = p.locator(`#${id}`);
  assert.equal(await field.getAttribute('aria-invalid'), 'true', `${id} is marked`);
  assert.match(await field.getAttribute('aria-describedby'), new RegExp(`${id}-error`), `${id} is described`);
  assert.equal(await p.evaluate(() => document.activeElement.id), id, `${id} has the focus`);
}
const fillShop = async () => {
  for (const [label, value] of [
    ['Eigene Domain', 'shop.localhost'],
    ['Link zum Impressum', 'https://www.example.test/impressum'],
    ['Link zur Datenschutzerklärung', 'https://www.example.test/datenschutz'],
    ['Straße und Hausnummer', 'Beispielweg 1'],
    ['Postleitzahl', '54321'],
    ['Ort', 'Beispielstadt'],
    ['Steuernummer oder USt-IdNr.', 'DE123456789'],
    ['IBAN', 'DE02 1203 0000 0000 2020 52'],
    ['BIC', 'BYLADEM1001'],
    ['Ansprechperson', 'Alex Beispiel'],
    ['Telefon', '+49 30 1234567'],
    ['E-Mail für Rückfragen', 'tickets@example.test'],
  ]) await page.getByLabel(label, { exact: true }).fill(value);
};
// A wrong IBAN saves nothing at all, also not the names changed with it.
await page.getByLabel('Name des Systems').fill('Kartenbüro');
await page.getByLabel('Veranstalter', { exact: true }).fill('Akademie Neu');
await fillShop();
await save(page);
await atField(page, 'shop-1-iban', 'Die IBAN stimmt nicht');
await page.locator('#shop-1-iban-error').getByText('Nichts wurde gespeichert.').waitFor();
await page.getByRole('alert').getByText('Nichts gespeichert. Bitte prüfen: IBAN.').waitFor();
assert.equal(await page.getByText('Gespeichert.', { exact: true }).count(), 0);
await shot(page, 'settings-iban-error-desktop-light');
await page.reload();
await page.getByLabel('IBAN', { exact: true }).waitFor();
assert.equal(await page.getByLabel('Name des Systems').inputValue(), 'Bestix');
assert.equal(await page.getByLabel('Veranstalter', { exact: true }).inputValue(), 'Akademie Beispielstadt');
assert.equal(await page.getByLabel('Ort', { exact: true }).inputValue(), '');
assert.equal(await page.title(), 'Bestix');
await fillShop();
await page.getByLabel('IBAN', { exact: true }).fill('DE02 1203 0000 0000 2020 51');
await save(page);
await page.getByText('Gespeichert.', { exact: true }).waitFor();
assert.equal(await page.locator('[aria-invalid="true"]').count(), 0);
await page.getByRole('button', { name: 'Domain prüfen' }).click();
await page.getByText('Unter dieser Domain erscheint Ihr Shop.').waitFor();
await shot(page, 'shop-settings-checked-desktop-light');
assert.equal(await page.getByRole('link', { name: 'Shop öffnen' }).getAttribute('href'), `${SHOP}/`);

// A second event with two ticket types, the second with one place only.
await go(page, desktop, 'Veranstaltungen');
await page.getByRole('link', { name: 'Neue Veranstaltung' }).click();
await page.getByLabel('Name', { exact: true }).fill('Fachtag Frühjahr 2027');
await page.getByLabel('Datum und Uhrzeit').fill('2027-03-13T09:00');
await page.getByLabel('Ort', { exact: true }).fill('Stadthalle Beispielstadt');
await page.getByLabel('Ende', { exact: true }).fill('2027-03-13T17:00');
await page.getByLabel('Straße und Hausnummer des Orts').fill('Beispielweg 1');
await page.getByLabel('Kurztext').fill('Ein Tag Vorträge und Austausch.');
await page.getByLabel('Beschreibung', { exact: true }).fill('Vier Vorträge, Mittagessen und Zeit für Gespräche.\nDie Teilnahmebescheinigung erhalten Sie nach der Veranstaltung.');
await page.getByLabel('Preis in Euro').fill('129');
await page.getByLabel('Plätze').fill('38');
await page.getByLabel('Erklärung zur Kartenart').fill('Alle Vorträge und Mittagessen');
await page.getByRole('button', { name: 'Weitere Kartenart' }).click();
// A second ticket type with the name of the first is refused.
await page.getByLabel('Bezeichnung').nth(1).fill('Teilnahmekarte');
await page.getByLabel('Preis in Euro').nth(1).fill('69');
// The message stands at the two fields, and the page goes there.
const atSecondName = async () => {
  await page.getByText('Kartenart 1 heißt ebenfalls „Teilnahmekarte“').waitFor();
  await page.getByText('Kartenart 2 heißt ebenfalls „Teilnahmekarte“').waitFor();
  await page.waitForFunction(() => {
    const field = document.activeElement;
    const names = [...document.querySelectorAll('input[id^="ticket-"][id$="-name"]')];
    const box = field.getBoundingClientRect();
    return field === names[1] && names.every((n) => n.getAttribute('aria-invalid') === 'true') && box.top >= 0 && box.bottom <= innerHeight;
  });
};
await page.getByRole('button', { name: 'Als Entwurf speichern' }).click();
await atSecondName();
await page.getByText('Nicht gespeichert. Die Kartenarten 1 und 2 heißen beide „Teilnahmekarte“').waitFor();
await shot(page, 'event-duplicate-name-desktop-light');
// Publishing leads to the same place instead of keeping the dialog open.
await page.getByRole('button', { name: 'Veröffentlichen' }).click();
await page.getByRole('button', { name: 'Jetzt veröffentlichen' }).click();
await page.getByRole('dialog').waitFor({ state: 'hidden' });
await atSecondName();
await page.getByText('Nicht veröffentlicht. Die Kartenarten 1 und 2').waitFor();
await page.getByLabel('Bezeichnung').nth(1).fill('Ermäßigte Karte');
assert.equal(await page.locator('input[aria-invalid="true"]').count(), 0, 'renamed: nothing is marked');
await page.getByLabel('Preis in Euro').nth(1).fill('69');
await page.getByLabel('Plätze').nth(1).fill('1');
await page.getByLabel('Erklärung zur Kartenart').nth(1).fill('In Ausbildung, mit Nachweis');
await page.getByText('Weitere Einstellungen').click();
await page.getByLabel('Höchstmenge je Bestellung').fill('4');
await page.getByRole('button', { name: 'Veröffentlichen' }).click();
await page.getByRole('button', { name: 'Jetzt veröffentlichen' }).click();
await page.getByText('ist veröffentlicht.').waitFor();

const SIZES = [
  { name: 'desktop', viewport: { width: 1280, height: 860 } },
  { name: 'tablet', viewport: { width: 820, height: 1180 } },
  { name: 'mobile', viewport: { width: 390, height: 844 } },
];

/** Buttons and fields of the shop are large enough for a finger. */
async function tappable(p, name) {
  const small = await p.evaluate(() =>
    [...document.querySelectorAll('header a, main button:not([role="checkbox"]), main input:not([type="checkbox"]), footer a, main label:has([role="checkbox"])')]
      .filter((e) => e.offsetParent && e.getBoundingClientRect().width > 1)
      .filter((e) => e.getBoundingClientRect().height < 44 || e.getBoundingClientRect().width < 44)
      .map((e) => `${e.tagName} ${e.textContent.trim() || e.getAttribute('aria-label') || e.id}`),
  );
  assert.deepEqual(small, [], `${name}: smaller than 44 px`);
}

async function shopShot(p, name) {
  await tappable(p, name);
  await shot(p, name);
}

/** The header is one line and the organizer's name keeps its words whole in it, on the narrowest common phone too. */
async function headerWhole(page, name) {
  await page.evaluate(() => document.fonts.ready);
  const usual = page.viewportSize();
  const widths = usual.width === PHONE.viewport.width ? [360, usual.width] : [usual.width];
  for (const width of widths) {
    await page.setViewportSize({ width, height: usual.height });
    const broken = await page
      .locator('header')
      .getByText('Akademie Beispielstadt')
      .evaluate((element) => {
        const node = element.firstChild;
        return [...node.textContent.matchAll(/\S+/g)]
          .filter((word) => {
            const range = document.createRange();
            range.setStart(node, word.index);
            range.setEnd(node, word.index + word[0].length);
            return range.getClientRects().length > 1;
          })
          .map((word) => word[0]);
      });
    assert.deepEqual(broken, [], `${name} at ${width} px: the organizer's name breaks inside a word`);
    assert.ok((await page.locator('header').boundingBox()).height <= 72, `${name} at ${width} px: the header takes two lines`);
  }
}

/** The whole purchase as a buyer does it. `quantity` cheap tickets stay sold out for later runs. */
async function buy(view, scheme) {
  const p = await open(view, scheme);
  const suffix = `${view.name}-${scheme}`;
  await p.goto(SHOP);
  await p.getByRole('heading', { level: 1, name: 'Veranstaltungen' }).waitFor();
  assert.equal(await p.title(), 'Veranstaltungen – Akademie Beispielstadt');
  assert.equal(await p.getByRole('button', { name: 'Anmelden' }).count(), 0);
  await shopShot(p, `shop-front-${suffix}`);
  if (view.name === 'mobile') {
    await largeText(p);
    const title = p.getByRole('heading', { level: 2, name: 'Fachtag Frühjahr 2027' });
    assert.ok((await title.evaluate((e) => parseFloat(getComputedStyle(e).fontSize))) >= 36, 'card title does not grow with the text');
    await readableLarge(p, `shop-front-large-text-${suffix}`);
  }
  await p.getByRole('link', { name: /Fachtag Frühjahr 2027/ }).click();
  await p.getByRole('heading', { level: 1, name: 'Fachtag Frühjahr 2027' }).waitFor();
  assert.ok(await p.getByRole('button', { name: 'Weiter' }).isDisabled());
  for (const text of ['Ein Tag Vorträge und Austausch.', '9:00 bis 17:00 Uhr', 'Beispielweg 1', 'Die Teilnahmebescheinigung erhalten Sie', 'In Ausbildung, mit Nachweis'])
    await p.getByText(text).waitFor();
  assert.equal(await p.title(), 'Fachtag Frühjahr 2027 – Akademie Beispielstadt');
  await p.waitForFunction(() => document.activeElement?.tagName === 'H1');
  await shopShot(p, `shop-event-empty-choice-${suffix}`);
  await p.getByRole('button', { name: 'Eine Teilnahmekarte mehr' }).click();
  await p.getByRole('button', { name: 'Eine Teilnahmekarte mehr' }).click();
  // Every chosen place lies there as a ticket, not holed before it is paid.
  const stack = p.getByRole('group', { name: 'Ihre Karten' });
  assert.equal(await stack.locator('[data-ticket] [data-punch="open"]').count(), 2);
  // With reduced motion the stack changes at once: nothing flies in or out.
  // Cards from the clicks above may still be flying.
  await p.waitForFunction(() => !document.getAnimations().some((a) => a.playState === 'running' && a.effect.target.closest('.ticket-stack')));
  await p.emulateMedia({ reducedMotion: 'reduce' });
  const moving = () =>
    p.evaluate(() => document.getAnimations().filter((a) => a.playState === 'running' && a.effect.target.closest('.ticket-stack') && a.effect.getComputedTiming().duration > 1).length);
  for (const change of ['mehr', 'weniger']) {
    await p.getByRole('button', { name: `Eine Teilnahmekarte ${change}` }).click();
    assert.equal(await moving(), 0, `ticket stack with reduced motion (${change})`);
  }
  await p.emulateMedia({ reducedMotion: null });
  assert.equal(await p.locator('[aria-current="step"]').innerText(), 'Karten');
  await shopShot(p, `shop-event-${suffix}`);
  // At the usual text size the header is one line: name and way back side by side.
  await headerWhole(p, `shop-event-${suffix}`);
  if (view.name === 'mobile' && scheme === 'light') {
    // Text twice as large: the organizer keeps its name and the order bar leaves the page readable.
    await largeText(p);
    const name = p.locator('header').getByText('Akademie Beispielstadt');
    assert.ok((await name.boundingBox())?.width >= 100, 'organizer name is gone');
    assert.ok(await name.evaluate((e) => e.scrollWidth <= e.clientWidth && e.scrollHeight <= e.clientHeight + 1), 'organizer name is cut off');
    // Header and order bar grow with the text, and what stays on the screen leaves most of it to the page.
    const bar = p.getByRole('button', { name: 'Weiter' }).locator('..');
    for (const [label, text] of [
      ['header link', p.locator('header').getByRole('link', { name: /^(Alle Veranstaltungen|Übersicht)$/ })],
      ['order bar', bar.getByText('2 × Teilnahmekarte')],
      ['order bar button', p.getByRole('button', { name: 'Weiter' })],
    ])
      assert.ok((await text.evaluate((e) => parseFloat(getComputedStyle(e).fontSize))) >= 28, `${label} does not grow with the text`);
    const covered = await p.evaluate(() =>
      [document.querySelector('header'), document.querySelector('[data-order-bar]')]
        .filter((e) => ['fixed', 'sticky'].includes(getComputedStyle(e).position))
        .reduce((sum, e) => sum + e.getBoundingClientRect().height, 0),
    );
    assert.ok(covered <= view.viewport.height / 3, `header and order bar cover ${covered}px`);
    await readableLarge(p, 'shop-event-large-text-mobile-light');
  }
  await p.getByRole('button', { name: 'Weiter' }).click();
  await p.getByRole('heading', { name: 'Ihre Angaben' }).waitFor();
  assert.equal(await p.title(), 'Ihre Angaben – Akademie Beispielstadt');
  await p.waitForFunction(() => document.activeElement?.tagName === 'H1');
  await p.getByRole('button', { name: 'Zahlungspflichtig bestellen' }).click();
  await p.getByText('Bitte geben Sie Ihren Namen an.').waitFor();
  // The first wrong field gets the focus and is not hidden under the header.
  await p.waitForFunction(() => {
    const field = document.activeElement;
    return field?.id === 'buyer-name' && field.getBoundingClientRect().top >= document.querySelector('header').getBoundingClientRect().bottom;
  });
  await shopShot(p, `shop-checkout-invalid-${suffix}`);
  await p.getByLabel('Name', { exact: true }).fill('Robin Beispiel');
  await p.getByLabel('E-Mail', { exact: true }).fill('robin@example');
  await p.getByText('Bitte geben Sie eine E-Mail-Adresse an').waitFor();
  await p.getByLabel('E-Mail', { exact: true }).fill('robin@example.test');
  // 258 € needs the address for the invoice.
  await p.getByLabel('Straße und Hausnummer').fill('Musterstraße 4');
  await p.getByLabel('Postleitzahl').fill('12345');
  await p.getByLabel('Ort', { exact: true }).fill('Beispielstadt');
  await p.getByLabel('Ich bestelle als Firma').click();
  await p.getByLabel('Firma', { exact: true }).fill('Praxis Beispiel');
  assert.equal(await p.getByText(/^Bitte geben Sie/).count(), 0, 'a corrected field has no error left');
  if (view.name === 'mobile') {
    const summary = await p.getByRole('heading', { name: 'Ihre Bestellung' }).boundingBox();
    const submit = await p.getByRole('button', { name: 'Zahlungspflichtig bestellen' }).boundingBox();
    assert.ok(summary.y < submit.y, 'what is ordered stands above the order button');
  }
  await p.reload();
  await p.getByRole('heading', { name: 'Ihre Angaben' }).waitFor();
  assert.equal(await p.getByLabel('Name', { exact: true }).inputValue(), 'Robin Beispiel', 'a reload keeps the inputs');
  await p.getByText('2 × Teilnahmekarte').waitFor();
  if (view.name !== 'mobile') assert.equal(await p.getByRole('group', { name: 'Ihre Karten' }).getByText('Robin Beispiel').count(), 2, 'the name is printed on the tickets');
  await shopShot(p, `shop-checkout-${suffix}`);
  if (view.name === 'mobile' && scheme === 'light') {
    await p.evaluate(() => (document.documentElement.style.fontSize = '200%'));
    const spilling = await p.evaluate(() => {
      const out = [];
      for (const el of document.querySelectorAll('main button[type="submit"], main .tabular-nums')) {
        const range = document.createRange();
        range.selectNodeContents(el);
        const text = range.getBoundingClientRect();
        const frame = (el.closest('button') ?? el.closest('[data-slot="card"]'))?.getBoundingClientRect();
        if (frame && (text.left < frame.left - 1 || text.right > frame.right + 1)) out.push(el.textContent.trim());
      }
      return out;
    });
    assert.deepEqual(spilling, [], 'text leaves its button or card');
    await shot(p, 'shop-checkout-large-text-mobile-light');
    await p.evaluate(() => (document.documentElement.style.fontSize = ''));
  }
  await p.getByRole('button', { name: 'Zahlungspflichtig bestellen' }).click();
  await p.getByRole('heading', { level: 1, name: 'Danke, Ihre Plätze sind reserviert' }).waitFor({ timeout: 60000 });
  await p.getByText('DE02 1203 0000 0000 2020 51').waitFor();
  await p.getByRole('img', { name: /QR-Code/ }).waitFor();
  const [download] = await Promise.all([p.waitForEvent('download'), p.getByRole('link', { name: 'Rechnung als PDF' }).click()]);
  assert.match(download.suggestedFilename(), /^Rechnung-RE-.*\.pdf$/);
  await p.reload();
  await p.getByRole('heading', { level: 1, name: 'Danke, Ihre Plätze sind reserviert' }).waitFor();
  await p.getByText('können Sie Ihre Karten als PDF in Ihrem Konto laden').waitFor();
  assert.equal(await p.getByText('noch nicht verschickt').count(), 0);
  assert.equal(await p.title(), 'Bestellung – Akademie Beispielstadt');
  await p.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  await p.getByRole('button', { name: 'Link kopieren' }).click();
  await p.getByText('Link kopiert').waitFor();
  assert.equal(await p.evaluate(() => navigator.clipboard.readText()), p.url());
  const tickets = p.getByRole('group', { name: 'Ihre Karten' }).locator('[data-ticket]');
  assert.equal(await tickets.locator('[data-punch="open"]').count(), 2, 'reserved tickets are not holed');
  await shopShot(p, `shop-done-${suffix}`);
  if (view.name === 'mobile') await readableLarge(p, `shop-done-large-text-${suffix}`);
  await p.evaluate(() => window.scrollTo(0, 0));
  await p.screenshot({ path: `${SHOTS}/shop-done-full-${suffix}.png`, fullPage: true });
  // Once the money is there the tickets are holed (the server's answer, changed to "paid").
  await p.route('**/api/shop/orders/*', async (r) => {
    const answer = await r.fetch();
    await r.fulfill({ response: answer, json: { ...(await answer.json()), status: 'paid', payment: null } });
  });
  await p.reload();
  await p.getByRole('heading', { level: 1, name: 'Ihre Zahlung ist angekommen' }).waitFor();
  assert.equal(await tickets.locator('[data-punch="holed"]').count(), 2);
  await p.screenshot({ path: `${SHOTS}/shop-paid-${suffix}.png`, fullPage: true });
  await p.context().close();
}

for (const view of SIZES) for (const scheme of ['light', 'dark']) await buy(view, scheme);

// Loading, no connection, sold out, and an event that does not exist.
const buyer = await open(SIZES[2], 'light');
await buyer.goto(SHOP);
await buyer.getByRole('link', { name: /Fachtag Frühjahr 2027/ }).click();
await buyer.getByRole('button', { name: 'Eine Ermäßigte Karte mehr' }).click();
await buyer.getByRole('button', { name: 'Eine Teilnahmekarte mehr' }).click();
await buyer.getByRole('button', { name: 'Weiter' }).click();
await buyer.getByLabel('Name', { exact: true }).fill('Kim Muster');
await buyer.getByLabel('E-Mail', { exact: true }).fill('kim@example.test');
assert.equal(await buyer.getByLabel('Straße und Hausnummer').count(), 0, 'no address under 250 €');
await buyer.route('**/api/shop/orders', (r) => r.abort());
await buyer.getByRole('button', { name: 'Zahlungspflichtig bestellen' }).click();
await buyer.getByText('Keine Verbindung zum Server').waitFor({ timeout: 60000 });
await shopShot(buyer, 'shop-order-failed-mobile-light');
await buyer.unroute('**/api/shop/orders');
await buyer.getByRole('button', { name: 'Zahlungspflichtig bestellen' }).click();
await buyer.getByRole('heading', { level: 1, name: 'Danke, Ihre Plätze sind reserviert' }).waitFor({ timeout: 60000 });
// Events saved before names had to differ: both lines show, with the payment data.
await buyer.route('**/api/shop/orders/*', async (r) => {
  const answer = await r.fetch();
  const order = await answer.json();
  await r.fulfill({ response: answer, json: { ...order, items: order.items.map((item) => ({ ...item, name: 'Teilnahmekarte' })) } });
});
await buyer.reload();
await buyer.getByText('DE02 1203 0000 0000 2020 51').waitFor({ timeout: 10000 });
assert.equal(await buyer.getByText('1 × Teilnahmekarte').count(), 2, 'both ticket types of the same name are listed');
await shot(buyer, 'shop-done-same-names-mobile-light');
await buyer.unroute('**/api/shop/orders/*');
await buyer.goto(SHOP);
await buyer.getByRole('link', { name: /Fachtag Frühjahr 2027/ }).click();
await buyer.getByText('ausverkauft').waitFor();
assert.equal(await buyer.getByRole('button', { name: 'Eine Ermäßigte Karte mehr' }).count(), 0);
await shopShot(buyer, 'shop-ticket-sold-out-mobile-light');
// No more than the limit per order: the plus button stops and says why.
for (let i = 0; i < 4; i++) await buyer.getByRole('button', { name: 'Eine Teilnahmekarte mehr' }).click();
assert.ok(await buyer.getByRole('button', { name: 'Eine Teilnahmekarte mehr' }).isDisabled());
await buyer.getByText('Höchstens 4 Karten je Bestellung.').waitFor();
await shopShot(buyer, 'shop-order-limit-mobile-light');
let answerShop;
const heldShop = new Promise((resolve) => (answerShop = resolve));
await buyer.route('**/api/shop/events/*', async (r) => {
  await heldShop;
  await r.continue();
});
await buyer.goto(`${SHOP}/#/`);
await buyer.getByRole('link', { name: /Fachtag Herbst 2027/ }).click();
await buyer.locator('[data-slot="skeleton"]').first().waitFor();
await shot(buyer, 'shop-loading-mobile-light');
answerShop();
await buyer.getByRole('heading', { level: 1, name: 'Fachtag Herbst 2027' }).waitFor();
await buyer.unroute('**/api/shop/events/*');
await buyer.goto(`${SHOP}/#/event/999999`);
await buyer.getByText('Diese Veranstaltung gibt es hier nicht').waitFor();
assert.equal(await buyer.getByRole('button', { name: 'Erneut versuchen' }).count(), 0);
await shot(buyer, 'shop-not-found-mobile-light');
await buyer.context().close();
// The same shop on the system address, and a shop with nothing on sale.
const elsewhere = await open(SIZES[0], 'light');
await elsewhere.goto(`${BASE_URL}/#/shop/1`);
await elsewhere.getByRole('heading', { level: 1, name: 'Veranstaltungen' }).waitFor();
await elsewhere.route('**/api/shop?*', async (r) => {
  const answer = await r.fetch();
  await r.fulfill({ response: answer, json: { ...(await answer.json()), events: [] } });
});
await elsewhere.reload();
await elsewhere.getByText('Zurzeit gibt es keine Karten').waitFor();
await shot(elsewhere, 'shop-front-empty-desktop-light');
// Long words and the words on the stub fit on small phones: nothing splits, nothing touches the tear line.
await elsewhere.unroute('**/api/shop?*');
await elsewhere.route('**/api/shop?*', async (r) => {
  const answer = await r.fetch();
  const front = await answer.json();
  const names = ['Werkstattgespräch', 'Informationsabend', 'Austauschabend'];
  const events = names.map((name, i) => ({ ...front.events[0], id: i + 1, name, sold_out: i === 0, from_cents: i === 1 ? 0 : 12900 }));
  await r.fulfill({ response: answer, json: { ...front, events } });
});
for (const width of [320, 390]) {
  await elsewhere.setViewportSize({ width, height: 800 });
  await elsewhere.reload();
  await elsewhere.getByText('Ausverkauft').waitFor();
  const misfits = await elsewhere.evaluate(async () => {
    await document.fonts.ready;
    const out = [];
    for (const el of document.querySelectorAll('[data-ticket] :is(h2, .ts b, .ts span)')) {
      const range = document.createRange();
      range.selectNodeContents(el);
      if (el.tagName === 'H2') {
        if (range.getClientRects().length > 1) out.push(`split: ${el.textContent}`);
      } else {
        const box = range.getBoundingClientRect();
        const stub = el.closest('.ts').getBoundingClientRect();
        if (box.left < stub.left + 3 || box.right > stub.right - 3) out.push(`touches the stub: ${el.textContent}`);
      }
    }
    return out;
  });
  assert.deepEqual(misfits, [], `${width}px`);
}
await elsewhere.context().close();

await checkMotion({ browser, base: BASE_URL, shop: SHOP, password: PASSWORD, shots: SHOTS, problems });

// Mails: the buyer got the order with its invoice; the organizer words them and writes to everyone.
{
  const order = await mails.find((m) => m.subject.startsWith('Ihre Bestellung'));
  assert.match(order.text, /Hallo .+,[\s\S]*Teilnahmekarte/);
  assert.match(order.text, /#\/(shop\/1\/)?order\/[\w-]+/);
  assert.match(order.files.join(), /^Rechnung-.*\.pdf$/);
  const received = await (await browser.newContext({ viewport: VIEWS[1].viewport, locale: 'de-DE' })).newPage();
  await received.setContent(order.html);
  await received.screenshot({ path: `${SHOTS}/mail-received-order-mobile.png`, fullPage: true });
  await received.context().close();

  await go(page, desktop, 'Mails');
  await page.getByLabel('Welche Mail').selectOption('day_before');
  await page.getByLabel('Betreff').fill('Bis morgen: {veranstaltung}');
  await page.getByLabel('Text', { exact: true }).fill('Hallo {nmae}');
  await page.getByRole('alert').getByText('Den Platzhalter {nmae} gibt es in dieser Mail nicht.').waitFor();
  await shot(page, 'mails-error-desktop-light');
  await page.getByLabel('Text', { exact: true }).fill('Hallo {name},\n\nbringen Sie gute Laune mit. Der Einlass beginnt um 8 Uhr.\n\n{veranstalter}');
  const frame = page.frameLocator('iframe[title="Vorschau der Mail"]');
  await frame.getByText('bringen Sie gute Laune mit').waitFor();
  await page.getByRole('button', { name: 'Speichern', exact: true }).click();
  await page.getByText('Gespeichert.', { exact: true }).waitFor();
  await page.getByRole('option', { name: 'Am Vortag (angepasst)' }).waitFor({ state: 'attached' });
  for (const view of VIEWS) {
    for (const scheme of ['light', 'dark']) {
      const p = await open(view, scheme);
      await p.goto(BASE_URL);
      await signIn(p);
      await go(p, view, 'Mails');
      await p.getByLabel('Welche Mail').selectOption('day_before');
      await p.frameLocator('iframe[title="Vorschau der Mail"]').getByText('gute Laune').waitFor();
      await shot(p, `mails-${view.name}-${scheme}`);
      await p.screenshot({ path: `${SHOTS}/mails-${view.name}-${scheme}-full.png`, fullPage: true, animations: 'disabled' });
      if (view === PHONE) await readableLarge(p, `mails-large-text-${view.name}-${scheme}`);
      await p.context().close();
    }
  }
  const subject = await page.getByLabel('Betreff').inputValue();
  await page.getByLabel('Betreff').fill('Noch ein Entwurf');
  await page.getByText('„Am Vortag“ ist noch nicht gespeichert.').waitFor();
  // The notice of the earlier save leaves with a motion.
  await page.getByText('Gespeichert.', { exact: true }).waitFor({ state: 'detached' });
  await shot(page, 'mails-unsaved-desktop-light');
  await asksBeforeLeaving(page, 'Betreff', 'mails');
  await page.getByLabel('Betreff').fill(subject);
  await page.getByText('noch nicht gespeichert').waitFor({ state: 'detached' });
  await page.getByRole('button', { name: 'Standardtext wiederherstellen' }).click();
  await page.getByRole('button', { name: 'Wiederherstellen', exact: true }).click();
  await page.getByText('Der Standardtext gilt wieder.').waitFor();

  const before = mails.received.length;
  await go(page, desktop, 'Veranstaltungen');
  await page.getByRole('link', { name: /Fachtag Frühjahr 2027/ }).click();
  await page.getByRole('button', { name: 'Nachricht an alle' }).click();
  await page.getByRole('button', { name: 'Jetzt senden' }).click();
  await page.getByRole('dialog').getByText('Die Nachricht braucht 1 bis 2000 Zeichen.').waitFor();
  await shot(page, 'message-dialog-empty-error-desktop-light');
  await page.getByRole('button', { name: 'Abbrechen' }).click();
  await page.getByRole('dialog').waitFor({ state: 'detached' });
  await page.getByRole('button', { name: 'Nachricht an alle' }).click();
  await page.getByLabel('Worum geht es?').selectOption('called_off');
  await page.getByRole('dialog').getByText('der Shop verkauft weiter').waitFor();
  await page.getByLabel('Worum geht es?').selectOption('changed');
  await page.getByLabel('Ihre Nachricht').fill('Wir beginnen eine halbe Stunde später.');
  await shot(page, 'message-dialog-desktop-light');
  await page.setViewportSize(VIEWS[1].viewport);
  await page.emulateMedia({ colorScheme: 'dark' });
  await shot(page, 'message-dialog-mobile-dark');
  await page.emulateMedia({ colorScheme: 'light' });
  await page.setViewportSize(VIEWS[0].viewport);
  await page.getByRole('button', { name: 'Jetzt senden' }).click();
  await page.getByText(/Die Mail geht an \d+ Person/).waitFor();
  await shot(page, 'message-sent-desktop-light');
  const changed = await mails.find((m) => m.subject.startsWith('Änderung'), before);
  assert.match(changed.text, /eine halbe Stunde später/);
  const event = page.url();

  // The other states of both places: loading, a failed load, no mail server, nobody to write to.
  for (const view of VIEWS) {
    for (const scheme of ['light', 'dark']) {
      const p = await open(view, scheme);
      await p.goto(BASE_URL);
      await signIn(p);
      const suffix = `${view.name}-${scheme}`;
      let release;
      const held = new Promise((resolve) => (release = resolve));
      await p.route('**/api/organizers/*/mails', async (r) => {
        await held;
        const answer = await r.fetch();
        await r.fulfill({ response: answer, json: { ...(await answer.json()), configured: false, failed: 2 } });
      });
      await go(p, view, 'Mails');
      await p.locator('main [data-slot="skeleton"]').first().waitFor();
      await shot(p, `mails-loading-${suffix}`);
      release();
      await p.getByText('Es werden noch keine Mails verschickt').waitFor();
      await p.getByText('2 Mails ließen sich').waitFor();
      await shot(p, `mails-no-server-${suffix}`);
      await p.unroute('**/api/organizers/*/mails');
      let built;
      const building = new Promise((resolve) => (built = resolve));
      await p.route('**/mails/*/preview', async (r) => {
        await building;
        await r.continue();
      });
      await p.reload();
      const blank = p.getByRole('region', { name: 'Vorschau mit Beispieldaten' }).locator('[data-slot="skeleton"]').first();
      await blank.waitFor();
      await blank.evaluate((e) => e.scrollIntoView({ block: 'center' }));
      await shot(p, `mails-preview-loading-${suffix}`);
      built();
      await p.locator('iframe[title="Vorschau der Mail"]').waitFor();
      await p.unroute('**/mails/*/preview');
      await p.route('**/api/organizers/*/mails', (r) => r.abort());
      await p.reload();
      await p.getByText('Keine Verbindung zum Server').waitFor();
      await shot(p, `mails-load-error-${suffix}`);
      await p.unroute('**/api/organizers/*/mails');
      for (const [name, info, text] of [
        ['empty', { configured: true, recipients: 0 }, 'Noch hat niemand bestellt.'],
        ['no-server', { configured: false, recipients: 3 }, 'kein Mailversand eingerichtet'],
        ['ready', null, 'mit reservierten oder bezahlten Plätzen'],
      ]) {
        if (info) await p.route('**/api/events/*/mails', (r) => r.fulfill({ json: info }));
        await p.goto(event);
        await p.reload();
        await p.getByText(text).waitFor();
        assert.equal(await p.getByRole('button', { name: 'Nachricht an alle' }).isDisabled(), info !== null);
        await shot(p, `participants-${name}-${suffix}`);
        await p.unroute('**/api/events/*/mails');
      }
      await p.context().close();
    }
  }
}

await checkPayments();

// Payments and invoices: a bank statement, ticking off by hand with its way back, reminder, storno and refund.
async function checkPayments() {
  const overview = () => page.evaluate(() => fetch('/api/payments?organizer=1').then((r) => r.json()));
  const choose = (p, content) =>
    p.getByLabel('Datei mit dem Kontoauszug').setInputFiles({ name: 'auszug.csv', mimeType: 'text/csv', buffer: Buffer.from(content) });
  const region = (p, name) => p.getByRole('list', { name, exact: true }).getByRole('listitem');
  const more = (row) => row.locator('summary').click();
  await go(page, desktop, 'Zahlungen');
  await region(page, 'Noch nicht bezahlt').first().waitFor();
  const reserved = (await overview()).open;
  const full = reserved.filter((o) => o.total_cents === 25800);
  const [first, second] = full;
  const other = reserved.find((o) => o.name === 'Kim Muster');
  const euro = (cents) => (cents / 100).toFixed(2).replace('.', ',');
  await shot(page, 'payments-open-desktop-light');

  await choose(page, '%PDF-1.7 not a statement');
  await page.getByText('Der Kontoauszug ist nicht lesbar').waitFor();
  await shot(page, 'payments-unreadable-desktop-light');

  const line = (amount, payer, purpose) => `"22.12.2026";"${payer}";"${purpose}";"${amount}";"EUR"\n`;
  await choose(
    page,
    '"Buchungstag";"Name Zahlungsbeteiligter";"Verwendungszweck";"Betrag";"Waehrung"\n' +
      line(euro(first.total_cents), 'Robin Beispiel', `Karten ${first.number}`) +
      line('200,00', 'Praxis Beispiel', `Rechnung ${second.number}`) +
      line(euro(other.total_cents), 'Kim Muster', 'Fachtag') +
      line('17,50', 'Toni Anders', 'Mitgliedsbeitrag') +
      line('-40,00', 'Stadtwerke', 'Abschlag'),
  );
  // Each number names the list it can be counted in.
  await page.getByText('1 Zahlung zugeordnet, 2 neu unter „Bitte prüfen“, 1 neu ohne passende Bestellung.').waitFor();
  // The counts stand in the notice before the lists are read anew.
  await region(page, 'Bitte prüfen').nth(1).waitFor();
  await region(page, 'Zahlungen ohne passende Bestellung').first().waitFor();
  assert.equal(await region(page, 'Bitte prüfen').count(), 2);
  assert.equal(await region(page, 'Zahlungen ohne passende Bestellung').count(), 1);
  await page.getByText('Der Kontoauszug ist nicht lesbar').waitFor({ state: 'detached' });
  await shot(page, 'payments-statement-desktop-light');
  await page.screenshot({ path: `${SHOTS}/payments-statement-full-desktop-light.png`, fullPage: true, animations: 'disabled' });

  // One filled button on the page, the upload; the rows stay calm.
  const filled = await page.locator('main [data-slot="button"].bg-primary').allInnerTexts();
  assert.deepEqual(filled.map((t) => t.trim()), ['Kontoauszug hochladen']);
  await assert.rejects(region(page, 'Noch nicht bezahlt').first().getByRole('button', { name: 'Stornieren' }).click({ timeout: 500 }));

  // Too little money: the question says so before the order counts as paid.
  await region(page, 'Bitte prüfen').filter({ hasText: 'Praxis Beispiel' }).getByRole('button', { name: 'Zuordnen' }).click();
  const short = `Es fehlen ${euro(second.total_cents - 20000)} €. Die Bestellung gilt trotzdem als bezahlt`;
  await page.getByRole('dialog').getByText(short).waitFor();
  await page.getByRole('dialog').getByText('Die E-Mail nennt den Fehlbetrag nicht.').waitFor();
  await shot(page, 'payments-assign-too-little-desktop-light');
  await page.getByRole('dialog').getByRole('button', { name: 'Zuordnen' }).click();
  // The sum under „Bezahlt“ counts what came in, and names what is missing.
  const paidCard = page.locator('main [data-slot="card"]').filter({ has: page.getByRole('heading', { name: 'Bezahlt', exact: true }) });
  await paidCard.getByText(`${euro(first.total_cents + 20000)} € eingegangen, ${euro(second.total_cents - 20000)} € fehlen`).waitFor();
  await shot(page, 'payments-too-little-desktop-light');
  await page.getByRole('button', { name: 'Rückgängig' }).click();
  await page.getByText('Die Zuordnung ist zurückgenommen.').waitFor();

  // Assigning with the suggested order.
  await region(page, 'Bitte prüfen').filter({ hasText: 'Kim Muster' }).getByRole('button', { name: 'Zuordnen' }).click();
  await page.getByRole('dialog').getByText(other.number).waitFor();
  await shot(page, 'payments-assign-desktop-light');
  await page.getByRole('dialog').getByRole('button', { name: 'Zuordnen' }).click();
  await region(page, 'Bezahlt').filter({ hasText: other.number }).waitFor();
  // An assignment has a way back too.
  await page.getByRole('button', { name: 'Rückgängig' }).click();
  await page.getByText('Die Zuordnung ist zurückgenommen.').waitFor();
  await region(page, 'Bitte prüfen').filter({ hasText: 'Kim Muster' }).getByRole('button', { name: 'Zuordnen' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Zuordnen' }).click();
  await region(page, 'Bezahlt').filter({ hasText: other.number }).waitFor();

  // By hand: the question names the consequence, then there is a way back.
  const row = region(page, 'Noch nicht bezahlt').filter({ hasText: second.number });
  await row.getByRole('button', { name: 'Als bezahlt markieren' }).click();
  await page.getByRole('dialog').getByText('Die Bestellseite zeigt das sofort').waitFor();
  await shot(page, 'payments-confirm-desktop-light');
  await page.getByRole('dialog').getByRole('button', { name: 'Als bezahlt markieren' }).click();
  await page.getByRole('button', { name: 'Rückgängig' }).waitFor();
  await region(page, 'Bezahlt').filter({ hasText: second.number }).waitFor();
  await shot(page, 'payments-marked-desktop-light');
  await page.getByRole('button', { name: 'Rückgängig' }).click();
  await page.getByText('Zurückgenommen, die Bestellung ist wieder offen.').waitFor();
  await row.waitFor();

  // Far down on a phone, the message and its way back are on screen at once, without scrolling.
  await page.setViewportSize({ width: 390, height: 640 });
  await row.getByRole('button', { name: 'Als bezahlt markieren' }).scrollIntoViewIfNeeded();
  await row.getByRole('button', { name: 'Als bezahlt markieren' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Als bezahlt markieren' }).click();
  await region(page, 'Bezahlt').filter({ hasText: second.number }).waitFor();
  const wayBack = page.getByRole('button', { name: 'Rückgängig' });
  await wayBack.waitFor();
  await page.waitForTimeout(400);
  const place = await wayBack.boundingBox();
  assert.ok(place.y >= 0 && place.y + place.height <= 640, `the way back is off screen: ${JSON.stringify(place)}`);
  // Nothing lies over it, not the floating menu either.
  await wayBack.click({ trial: true, timeout: 2000 });
  await shot(page, 'payments-marked-mobile-light');
  await wayBack.click();
  await page.getByText('Zurückgenommen, die Bestellung ist wieder offen.').waitFor();
  await page.getByRole('button', { name: 'Meldung schließen' }).click();
  await page.getByText('Zurückgenommen, die Bestellung ist wieder offen.').waitFor({ state: 'detached' });
  await page.setViewportSize(VIEWS[0].viewport);
  await row.waitFor();

  await more(row);
  await row.getByRole('button', { name: 'Erinnern' }).click();
  await page.getByRole('dialog').getByText(second.number).first().waitFor();
  assert.match(await page.getByRole('link', { name: 'Im Mailprogramm öffnen' }).getAttribute('href'), /^mailto:.*example\.test\?subject=/);
  await shot(page, 'payments-reminder-desktop-light');
  await page.getByRole('button', { name: 'Als erinnert vermerken' }).click();
  await row.getByText('erinnert am').waitFor();

  // Put aside and fetch back.
  await region(page, 'Zahlungen ohne passende Bestellung').getByRole('button', { name: 'Gehört nicht hierher' }).click();
  await page.getByText('Ausgeblendet (1)').click();
  await page.getByRole('button', { name: 'Zurückholen' }).click();
  await region(page, 'Zahlungen ohne passende Bestellung').first().waitFor();

  // Storno of a paid order: the refund stays listed until it is done.
  await more(region(page, 'Bezahlt').filter({ hasText: first.number }));
  await region(page, 'Bezahlt').filter({ hasText: first.number }).getByRole('button', { name: 'Stornieren' }).click();
  await page.getByRole('dialog').getByText('lässt sich nicht zurücknehmen').waitFor();
  await page.getByRole('dialog').getByText('E-Mail „Storno“ mit der Stornorechnung').waitFor();
  await shot(page, 'payments-storno-desktop-light');
  await page.setViewportSize(PHONE.viewport);
  await page.emulateMedia({ colorScheme: 'dark' });
  await shot(page, 'payments-storno-mobile-dark');
  await page.emulateMedia({ colorScheme: 'light' });
  await shot(page, 'payments-storno-mobile-light');
  await page.setViewportSize(VIEWS[0].viewport);
  await page.getByRole('dialog').getByRole('button', { name: 'Stornieren' }).click();
  await region(page, 'Erstattung offen').filter({ hasText: first.number }).waitFor();

  for (const view of VIEWS) {
    for (const scheme of ['light', 'dark']) {
      const p = await open(view, scheme);
      await signIn(p);
      await go(p, view, 'Zahlungen');
      await region(p, 'Erstattung offen').first().waitFor();
      await shot(p, `payments-${view.name}-${scheme}`);
      await p.screenshot({ path: `${SHOTS}/payments-full-${view.name}-${scheme}.png`, fullPage: true, animations: 'disabled' });
      await region(p, 'Noch nicht bezahlt').first().getByRole('button', { name: 'Als bezahlt markieren' }).click();
      await p.getByRole('dialog').waitFor();
      await shot(p, `payments-question-${view.name}-${scheme}`);
      await p.getByRole('button', { name: 'Abbrechen' }).click();
      await p.getByRole('dialog').waitFor({ state: 'detached' });
      await go(p, view, 'Rechnungen');
      await p.getByRole('list', { name: 'Rechnungen' }).getByRole('listitem').first().waitFor();
      await shot(p, `invoices-${view.name}-${scheme}`);
      await go(p, view, 'Team');
      await p.getByText('Sam Beispiel').waitFor();
      await shot(p, `team-${view.name}-${scheme}`);
      await checkStates(p, view, `${view.name}-${scheme}`);
      await p.context().close();
    }
  }

  await region(page, 'Erstattung offen').filter({ hasText: first.number }).getByRole('button', { name: 'Als erstattet vermerken' }).click();
  await page.getByRole('dialog').getByRole('button', { name: 'Ist erstattet' }).click();
  await page.getByRole('list', { name: 'Erstattung offen' }).waitFor({ state: 'detached' });

  await go(page, desktop, 'Rechnungen');
  await page.getByText(`Storno zu ${first.number}`).waitFor();
  for (const [name, pattern] of [['Liste als CSV', /^Rechnungen\.csv$/], ['Liste als PDF', /^Rechnungen\.pdf$/], [`${first.number} als PDF`, /^Rechnung-.*\.pdf$/]]) {
    const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('link', { name }).click()]);
    assert.match(download.suggestedFilename(), pattern);
  }

}

// Loading, no connection, a statement that cannot be read, nothing yet, and very many long entries: at every
// size and in both looks.
async function checkStates(p, view, suffix) {
  const lists = { Zahlungen: ['**/api/payments?*', 'payments'], Rechnungen: ['**/api/invoices?*', 'invoices'] };
  const leave = () => go(p, view, 'Übersicht');
  const answer = (pattern, json) => p.route(pattern, (r) => r.fulfill({ json }));
  for (const [title, [pattern, file]] of Object.entries(lists)) {
    await leave();
    let release;
    const held = new Promise((resolve) => (release = resolve));
    await p.route(pattern, async (r) => {
      await held;
      await r.continue();
    });
    await go(p, view, title);
    await p.locator('main [data-slot="skeleton"]').first().waitFor();
    await shot(p, `${file}-loading-${suffix}`);
    release();
    await p.locator('main [data-slot="skeleton"]').first().waitFor({ state: 'detached' });
    await p.unroute(pattern);

    await leave();
    await p.route(pattern, (r) => r.abort());
    await go(p, view, title);
    await p.getByText('Keine Verbindung zum Server').waitFor();
    await shot(p, `${file}-load-error-${suffix}`);
    await p.unroute(pattern);
    await p.getByRole('button', { name: 'Erneut versuchen' }).click();
    await p.locator('main ul li').first().waitFor();

    await leave();
    const nothing = { open: [], paid: [], refunds: [], review: [], dismissed: [], can_manage: true, can_import: true };
    await answer(pattern, file === 'payments' ? nothing : []);
    await go(p, view, title);
    await p.getByRole('heading', { name: title === 'Zahlungen' ? 'Noch keine Zahlungen' : 'Noch keine Rechnung' }).waitFor();
    await shot(p, `${file}-empty-${suffix}`);
    await p.unroute(pattern);
  }

  await leave();
  await go(p, view, 'Zahlungen');
  await p.getByLabel('Datei mit dem Kontoauszug').setInputFiles({ name: 'auszug.pdf', mimeType: 'text/csv', buffer: Buffer.from('%PDF-1.7') });
  await p.getByText('Der Kontoauszug ist nicht lesbar').waitFor();
  await shot(p, `payments-unreadable-${suffix}`);

  // Many entries with long names: the first ten, the rest on request, and a search.
  const name = (i) => `Maximiliane-Friederike Beispielhausen-Mustermann ${i} (Gemeinschaftspraxis für Beispielmedizin)`;
  const orders = Array.from({ length: 34 }, (_, i) => ({
    order_id: 1000 + i, number: `RE-2026-${String(i + 100).padStart(4, '0')}`, name: name(i + 1),
    event: 'Jahrestagung der Beispielregion mit sehr langem Veranstaltungsnamen', status: 'reserved', total_cents: 25800,
    received_cents: 0, due_cents: 0, reserved_until: '2027-01-15T12:00:00Z', paid_at: null, reminded_at: null, manage: true,
  }));
  const bills = orders.map((o) => ({ id: o.order_id, number: o.number, kind: 'invoice', cancels: null, issued_at: '2026-12-22T10:00:00Z', buyer_name: o.name, event: o.event, total_cents: o.total_cents }));
  for (const [title, list, data] of [
    ['Zahlungen', 'Noch nicht bezahlt', { open: orders, paid: [], refunds: [], review: [], dismissed: [], can_manage: true, can_import: true }],
    ['Rechnungen', 'Rechnungen', bills],
  ]) {
    const [pattern, file] = lists[title];
    await leave();
    await answer(pattern, data);
    await go(p, view, title);
    const rows = p.getByRole('list', { name: list, exact: true }).getByRole('listitem');
    await rows.first().waitFor();
    assert.equal(await rows.count(), 10);
    await shot(p, `${file}-many-${suffix}`);
    await p.getByRole('button', { name: '10 weitere anzeigen' }).click();
    assert.equal(await rows.count(), 20);
    await p.getByLabel('Suchen').fill('RE-2026-0133');
    assert.equal(await rows.count(), 1);
    await shot(p, `${file}-search-${suffix}`);
    await p.getByLabel('Suchen').fill('gibt es nicht');
    await p.getByText('Nichts passt zur Suche.').first().waitFor();
    await p.getByLabel('Suchen').fill('');
    if (view.name === 'mobile') await readableLarge(p, `${file}-many-large-text-${suffix}`);
    await p.unroute(pattern);
  }
}

// Past events: below the coming ones, marked as over, no longer shown as on sale.
const addEvent = async (name, start, publish) => {
  await go(page, desktop, 'Veranstaltungen');
  await page.getByRole('link', { name: 'Neue Veranstaltung' }).click();
  await page.getByLabel('Name', { exact: true }).fill(name);
  await page.getByLabel('Datum und Uhrzeit').fill(start);
  await page.getByLabel('Ort', { exact: true }).fill('Forum am Park');
  await page.getByLabel('Preis in Euro').fill('25');
  await page.getByLabel('Plätze').fill('60');
  if (publish) {
    await page.getByRole('button', { name: 'Veröffentlichen' }).click();
    await page.getByRole('button', { name: 'Jetzt veröffentlichen' }).click();
    await page.getByText('ist veröffentlicht.').waitFor();
  } else {
    await page.getByRole('button', { name: 'Als Entwurf speichern' }).click();
    await page.getByText('Als Entwurf gespeichert.').waitFor();
  }
};
await addEvent('Frühlingsabend', '2027-05-09T18:00', true);
await addEvent('Winterrunde', '2025-01-15T18:00', false);
execFileSync('cargo', ['run', '--quiet', '--example', 'age_event', '--', 'Frühlingsabend'], { stdio: 'inherit' });

async function checkPast(p, view, name) {
  await go(p, view, 'Veranstaltungen');
  const coming = p.getByRole('list', { name: 'Kommende Veranstaltungen' }).getByRole('listitem');
  const past = p.getByRole('list', { name: 'Vergangene Veranstaltungen' }).getByRole('listitem');
  await past.first().waitFor();
  assert.equal(await coming.filter({ hasText: 'Frühlingsabend' }).count(), 0);
  assert.equal(await coming.filter({ hasText: 'Vorbei' }).count(), 0);
  assert.ok((await coming.count()) > 0);
  assert.equal(await past.count(), 2);
  // The one that ended last comes first.
  assert.match(await past.nth(0).innerText(), /Frühlingsabend[\s\S]*Vorbei/);
  assert.match(await past.nth(1).innerText(), /Winterrunde[\s\S]*Vorbei/);
  assert.equal(await past.filter({ hasText: 'Veröffentlicht' }).count(), 0);
  assert.equal(await past.locator('[data-punch="holed"]').count(), 0);
  const lists = await p.locator('ul.event-tickets').evaluateAll((l) => l.map((e) => e.getAttribute('aria-label')));
  assert.deepEqual(lists, ['Kommende Veranstaltungen', 'Vergangene Veranstaltungen']);
  await shot(p, name);
  await p.screenshot({ path: `${SHOTS}/${name}-full.png`, fullPage: true, animations: 'disabled' });
}

// The page of one event says the same as the list: over without a way into the shop, coming with it.
async function checkDetail(p, view, suffix) {
  const openEvent = async (name) => {
    await go(p, view, 'Veranstaltungen');
    await p.getByRole('link', { name: new RegExp(name) }).click();
    await p.getByRole('heading', { level: 1, name }).waitFor();
  };
  const main = p.locator('main');
  const shopLink = main.getByRole('link', { name: 'Im Shop ansehen' });
  const stubs = main.locator('[data-ticket] .stub-word').filter({ visible: true });

  await openEvent('Fachtag Herbst 2027');
  await main.getByText('Veröffentlicht', { exact: true }).waitFor();
  assert.equal(await shopLink.count(), 1);
  assert.equal(await stubs.count(), 0);
  await shot(p, `event-coming-${suffix}`);

  await openEvent('Frühlingsabend');
  await main.locator('[data-notice]').getByText('Vorbei', { exact: true }).waitFor();
  assert.equal(await shopLink.count(), 0);
  assert.equal(await main.getByText('Veröffentlicht', { exact: true }).count(), 0);
  assert.equal(await stubs.innerText(), 'Vorbei');
  assert.equal(await main.locator('[data-ticket]').filter({ visible: true }).locator('[data-punch="holed"]').count(), 0);
  await shot(p, `event-past-${suffix}`);

  // A draft whose date has gone by is over too, and can still be moved.
  await openEvent('Winterrunde');
  await main.locator('[data-notice]').getByText('Vorbei', { exact: true }).waitFor();
  assert.equal(await stubs.innerText(), 'Vorbei');
  assert.ok(await p.getByLabel('Datum und Uhrzeit').isEditable());
  await shot(p, `event-past-draft-${suffix}`);
}
for (const view of VIEWS) {
  for (const scheme of ['light', 'dark']) {
    const p = await open(view, scheme);
    await p.goto(BASE_URL);
    await signIn(p);
    await checkPast(p, view, `events-past-${view.name}-${scheme}`);
    await checkDetail(p, view, `${view.name}-${scheme}`);
    await p.context().close();
  }
}

// A draft moved to a coming date is no longer over, without reloading.
await go(page, desktop, 'Veranstaltungen');
await page.getByRole('link', { name: /Winterrunde/ }).click();
await page.locator('main [data-notice]').getByText('Vorbei', { exact: true }).waitFor();
await page.getByLabel('Datum und Uhrzeit').fill('2027-11-20T18:00');
await page.getByRole('button', { name: 'Als Entwurf speichern' }).click();
await page.getByText('Als Entwurf gespeichert.').waitFor();
await page.locator('main [data-notice]').getByText('Vorbei', { exact: true }).waitFor({ state: 'detached' });

// Delete again: the full lifecycle is reachable in the interface.
await go(page, desktop, 'Gruppen');
await go(page, desktop, 'Team');
await page.getByRole('button', { name: 'Löschen' }).click();
await page.getByRole('dialog', { name: 'Sam Beispiel löschen?' }).waitFor();
await shot(page, 'delete-confirm-desktop-light');
await page.getByRole('button', { name: 'Endgültig löschen' }).click();
await page.locator('main').getByRole('heading', { name: 'Sam Beispiel' }).waitFor({ state: 'detached' });

// With several organizers the message names whose shop it means, also where the page lands: the first shop is the
// one furthest from the summary at the save button.
execFileSync('target/debug/bestix', ['organizer', 'create', '--name', 'Verein Beispielhausen'], { stdio: 'ignore' });
/** Contrast of the field's border against its card (WCAG 1.4.11 asks for 3). */
const borderContrast = (input) => {
  const canvas = document.createElement('canvas').getContext('2d', { willReadFrequently: true });
  const paint = (...colors) => {
    for (const color of ['#000', ...colors]) {
      canvas.fillStyle = color;
      canvas.fillRect(0, 0, 1, 1);
    }
    const [r, g, b] = [...canvas.getImageData(0, 0, 1, 1).data].map((v) => (v / 255 <= 0.04045 ? v / 255 / 12.92 : ((v / 255 + 0.055) / 1.055) ** 2.4));
    return 0.2126 * r + 0.7152 * g + 0.0722 * b;
  };
  const card = getComputedStyle(input.closest('[data-slot="card"]')).backgroundColor;
  const [a, b] = [paint(card, getComputedStyle(input).borderTopColor), paint(card)].sort((x, y) => y - x);
  return (a + 0.05) / (b + 0.05);
};
/** Seen as the page stands: inside the window and under none of the floating bars. */
const inSight = (element) => {
  const r = element.getBoundingClientRect();
  return [r.top + 2, r.bottom - 2].every((y) => element.contains(document.elementFromPoint(r.left + 4, y)));
};
for (const view of VIEWS) {
  for (const scheme of ['light', 'dark']) {
    const p = await open(view, scheme);
    await signIn(p);
    await go(p, view, 'Einstellungen');
    await p.locator('#organizer-1').fill('Akademie Neu');
    await p.locator('#shop-1-iban').fill('DE02 1203 0000 0000 2020 52');
    await p.getByRole('button', { name: 'Speichern', exact: true }).click();
    const sentence = p.locator('#shop-1-iban-error');
    await sentence.getByText('Shop von Akademie Neu: Die IBAN stimmt nicht. Bitte prüfen Sie die Ziffern. Nichts wurde gespeichert.').waitFor();
    assert.equal(await p.evaluate(() => document.activeElement.id), 'shop-1-iban');
    assert.ok(await sentence.evaluate(inSight), `${view.name} ${scheme}: the sentence is in sight`);
    const contrast = await p.locator('#shop-1-iban').evaluate(borderContrast);
    assert.ok(contrast >= 3, `${view.name} ${scheme}: border contrast ${contrast.toFixed(2)}`);
    await shot(p, `settings-error-field-${view.name}-${scheme}`);
    const summary = p.getByRole('alert').getByText('Nichts gespeichert. Bitte prüfen: IBAN im Shop von Akademie Neu.');
    await summary.waitFor();
    await summary.scrollIntoViewIfNeeded();
    await shot(p, `settings-error-summary-${view.name}-${scheme}`);
    await p.reload();
    await p.locator('#shop-2-iban').waitFor();
    assert.equal(await p.locator('#organizer-1').inputValue(), 'Akademie Beispielstadt');
    await p.context().close();
  }
}

// Saved, but the page cannot read it back: it says both, and no error.
for (const view of VIEWS) {
  const p = await open(view, 'light');
  await signIn(p);
  await go(p, view, 'Einstellungen');
  await p.locator('#shop-1-iban').waitFor();
  await p.route('**/api/organizers/*/shop', (r) => (r.request().method() === 'GET' ? r.abort() : r.continue()));
  await p.getByRole('button', { name: 'Speichern', exact: true }).click();
  await p.getByText('Gespeichert.', { exact: true }).waitFor();
  const stale = p.getByText('Ihre Angaben sind gespeichert. Die Seite ließ sich danach nicht neu laden');
  await stale.waitFor();
  assert.equal(await p.getByRole('alert').count(), 0);
  assert.equal(await p.getByRole('button', { name: 'Fehler' }).count(), 0);
  await p.evaluate(() => window.scrollTo(0, document.body.scrollHeight));
  await shot(p, `settings-saved-not-reloaded-${view.name}-light`);
  await p.context().close();
}

// On a touch screen the cross of a window is large enough for a finger.
{
  const touch = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true, locale: 'de-DE' });
  const p = await touch.newPage();
  p.on('pageerror', (e) => problems.push(e.message));
  await signIn(p);
  await go(p, PHONE, 'Gruppen');
  await p.getByRole('button', { name: 'Neue Gruppe' }).click();
  const cross = p.getByRole('dialog').getByRole('button', { name: 'Schließen' });
  await p.waitForFunction(() => !document.getAnimations().some((a) => a.effect.target.closest('[data-slot="dialog-content"]')));
  const box = await cross.boundingBox();
  assert.ok(box.width >= 44 && box.height >= 44, `close button ${box.width}x${box.height}`);
  // A tablet under a finger zooms into fields with letters below 16px.
  await p.setViewportSize({ width: 820, height: 1180 });
  const letters = await p.getByRole('dialog').getByLabel('Name').evaluate((e) => parseFloat(getComputedStyle(e).fontSize));
  assert.ok(letters >= 16, `field letters ${letters}px`);
  await touch.close();
}

// Nothing is cut off or runs together on a narrow screen, also with very long words and large text.
{
  const p = await open(PHONE, 'light');
  await signIn(p);
  await go(p, PHONE, 'Gruppen');
  await p.route('**/api/groups*', async (r) => {
    if (r.request().method() !== 'GET') return r.continue();
    const answer = await r.fetch();
    const groups = (await answer.json()).map((g) => ({ ...g, organizer_name: 'Akademie Beispielstadt' }));
    await r.fulfill({ response: answer, json: groups });
  });
  await p.reload();
  await p.getByText(/Personen? · nur bei/).first().waitFor();
  await p.unroute('**/api/groups*');

  // With two organizers, the groups they share by name can be told apart.
  await go(p, PHONE, 'Team');
  await p.getByRole('button', { name: 'Person einladen' }).click();
  const labels = await p.getByRole('dialog').locator('fieldset label').allTextContents();
  assert.equal(new Set(labels.map((l) => l.trim())).size, labels.length, `groups look alike: ${labels.join(', ')}`);
  await p.getByRole('dialog').locator('fieldset label').last().scrollIntoViewIfNeeded();
  await shot(p, 'people-invite-groups-mobile-light');
  await p.getByRole('dialog').getByRole('button', { name: 'Abbrechen' }).click();
  await p.getByRole('dialog').waitFor({ state: 'detached' });

  await go(p, PHONE, 'Veranstaltungen');
  await p.getByRole('link', { name: 'Neue Veranstaltung' }).click();
  await p.getByLabel('Name', { exact: true }).fill('Zusammenarbeitsentwicklungsmöglichkeitenkongress');
  await p.getByLabel('Datum und Uhrzeit').fill('2027-06-18T09:00');
  await p.getByLabel('Ort', { exact: true }).fill('Forum');
  await p.getByLabel('Preis in Euro').fill('10');
  await p.getByRole('button', { name: 'Veröffentlichen' }).click();
  const publish = p.getByRole('button', { name: 'Jetzt veröffentlichen' });
  await publish.waitFor();
  await p.waitForFunction(() => !document.getAnimations().some((a) => a.effect.target.closest('[data-slot="dialog-content"]')));
  const button = await publish.boundingBox();
  const frame = await p.getByRole('dialog').boundingBox();
  assert.ok(button.x + button.width <= frame.x + frame.width, 'publish button is cut off');
  await shot(p, 'dialog-publish-long-mobile-light');
  await p.getByRole('button', { name: 'Abbrechen' }).click();
  await p.getByRole('dialog').waitFor({ state: 'detached' });

  // Text twice as large: the entries of the bottom bar stay apart.
  await p.evaluate(() => (document.documentElement.style.fontSize = '200%'));
  const spilling = await p.evaluate(() =>
    [...document.querySelectorAll('nav li > :is(a, button)')]
      .filter((e) => e.offsetParent && e.scrollWidth > e.clientWidth)
      .map((e) => e.textContent.trim()),
  );
  assert.deepEqual(spilling, [], 'bottom bar entries overlap');
  // The choice in the top bar stops growing too, so that it stays inside the bar.
  assert.ok((await p.locator('#organizer-top').evaluate((e) => parseFloat(getComputedStyle(e).fontSize))) <= 16, 'organizer choice outgrows the bar');
  await p.context().close();
}

// What was typed for an event is not thrown away without asking; the name of the application stays whole.
{
  const p = await open(PHONE, 'light');
  await signIn(p);
  await p.setViewportSize({ width: 320, height: 700 });
  const title = p.locator('header').getByText('Bestix', { exact: true });
  assert.ok(await title.evaluate((e) => e.scrollWidth <= e.clientWidth), 'the name of the application is cut off');
  await p.setViewportSize(PHONE.viewport);
  await go(p, PHONE, 'Veranstaltungen');
  await p.getByRole('link', { name: 'Neue Veranstaltung' }).click();
  await p.getByLabel('Name', { exact: true }).fill('Nicht gespeichert');
  await p.getByRole('link', { name: 'Alle Veranstaltungen' }).click();
  const ask = p.getByRole('dialog', { name: 'Eingaben verwerfen?' });
  await ask.waitFor();
  await shot(p, 'event-leave-mobile-light');
  await ask.getByRole('button', { name: 'Abbrechen' }).click();
  await ask.waitFor({ state: 'detached' });
  assert.equal(await p.getByLabel('Name', { exact: true }).inputValue(), 'Nicht gespeichert');
  await p.getByRole('link', { name: 'Alle Veranstaltungen' }).click();
  await ask.getByRole('button', { name: 'Verwerfen' }).click();
  await p.getByRole('heading', { level: 1, name: 'Veranstaltungen' }).waitFor();
  // Nothing typed, nothing to ask.
  await p.getByRole('link', { name: 'Neue Veranstaltung' }).click();
  await p.getByRole('heading', { level: 1, name: 'Neue Veranstaltung' }).waitFor();
  await p.getByRole('link', { name: 'Alle Veranstaltungen' }).click();
  await p.getByRole('heading', { level: 1, name: 'Veranstaltungen' }).waitFor();
  await readableLarge(p, 'events-large-text-mobile-light');
  // The settings ask as well, for the general fields and for those of a shop, and not once they are saved.
  await go(p, PHONE, 'Einstellungen');
  const city = p.locator('#shop-1-city');
  await city.waitFor();
  const stored = await city.inputValue();
  const overview = p.getByRole('navigation').getByRole('link', { name: 'Übersicht' });
  for (const field of [city, p.locator('#app-name')]) {
    const before = await field.inputValue();
    await field.fill('Nicht gespeichert');
    await overview.click();
    await ask.waitFor();
    await shot(p, 'settings-leave-mobile-light');
    await ask.getByRole('button', { name: 'Abbrechen' }).click();
    await ask.waitFor({ state: 'detached' });
    assert.equal(await field.inputValue(), 'Nicht gespeichert');
    await field.fill(before);
  }
  await city.fill('Neustadt');
  await p.getByRole('button', { name: 'Speichern', exact: true }).click();
  await p.getByText('Gespeichert.', { exact: true }).waitFor();
  await overview.click();
  await p.getByText('Alles in Ordnung').waitFor();
  await go(p, PHONE, 'Einstellungen');
  await city.waitFor();
  await city.fill(stored);
  await overview.click();
  await ask.getByRole('button', { name: 'Verwerfen' }).click();
  await p.getByText('Alles in Ordnung').waitFor();
  // The assistant page says what its technical words mean.
  await go(p, PHONE, 'Assistent');
  await p.getByText('Zugangsschlüssel').first().waitFor();
  // The placeholders of the overview stay on the screen with large text too; the figures are held back to see them.
  let release;
  const held = new Promise((resolve) => (release = resolve));
  await p.route('**/api/reports?*', async (r) => {
    await held;
    await r.continue();
  });
  await p.goto(`${BASE_URL}/#/`);
  await p.reload();
  await p.locator('[data-skeleton="tile"]').first().waitFor({ state: 'attached' });
  await largeText(p);
  const [wide, screen] = await p.evaluate(() => [document.documentElement.scrollWidth, innerWidth]);
  assert.ok(wide <= screen, `overview while loading: horizontal scrolling with large text (${wide} > ${screen})`);
  await largeText(p, false);
  release();
  await p.unrouteAll({ behavior: 'wait' });
  // No page of the administration cuts anything off with large text.
  const cut = {};
  for (const route of ['', 'events', 'events/new', 'events/1', 'people', 'groups', 'assistant', 'settings', 'account', 'payments', 'invoices']) {
    await p.goto(`${BASE_URL}/#/${route}`);
    await p.getByRole('heading', { level: 1 }).waitFor();
    await p.waitForLoadState('networkidle');
    await largeText(p);
    const found = await spilled(p);
    const [wide, screen] = await p.evaluate(() => [document.documentElement.scrollWidth, innerWidth]);
    if (found.length || wide > screen) cut[route || 'overview'] = { found, wide };
    await p.screenshot({ path: `${SHOTS}/admin-large-text-${route.replace('/', '-') || 'overview'}.png`, fullPage: true, animations: 'disabled' });
    await largeText(p, false);
  }
  assert.deepEqual(cut, {}, 'cut off with large text');
  await p.context().close();
}

// A shop that cannot be loaded keeps its message away from the screen edges.
{
  const p = await open(PHONE, 'light');
  await p.route('**/api/shop?*', (r) => r.abort());
  await p.goto(`${BASE_URL}/#/shop/1`);
  const notice = p.getByRole('alert');
  await notice.waitFor();
  assert.ok((await notice.boundingBox()).x >= 12, 'load error touches the edge');
  await p.context().close();
}

// A group of one organizer keeps exactly the ticked rights; which rights are an organizer's, the service says.
{
  const p = await open(VIEWS[0], 'light');
  await signIn(p);
  await go(p, VIEWS[0], 'Gruppen');
  const stored = async () => (await (await p.request.get(`${BASE_URL}/api/groups`)).json()).find((g) => g.name === 'Kasse Beispielhausen');
  const card = p.getByRole('listitem').filter({ has: p.getByRole('heading', { name: 'Kasse Beispielhausen' }) });
  const tick = (label) => p.getByRole('dialog').getByLabel(label, { exact: true }).click();
  await p.getByRole('button', { name: 'Neue Gruppe' }).click();
  await p.getByLabel('Name').fill('Kasse Beispielhausen');
  // Ticked while the group still applies everywhere: the system right has to drop out with the choice below.
  for (const label of ['Team und Gruppen verwalten', 'Veranstaltungen ansehen', 'Zahlungen, Rechnungen und Storno']) await tick(label);
  await p.getByLabel('Gilt für').selectOption({ label: 'nur Verein Beispielhausen' });
  await p.getByRole('button', { name: 'Speichern', exact: true }).click();
  await card.waitFor();
  assert.deepEqual((await stored()).rights.toSorted(), ['events.view', 'payments.manage']);
  await card.getByRole('button', { name: 'Bearbeiten' }).click();
  await tick('Veranstaltungen ansehen');
  await tick('Bestellungen ansehen');
  await p.getByRole('button', { name: 'Speichern', exact: true }).click();
  await card.getByText('Bestellungen ansehen, Zahlungen, Rechnungen und Storno', { exact: true }).waitFor();
  assert.deepEqual((await stored()).rights.toSorted(), ['orders.view', 'payments.manage']);
  // A right the service adds later is saved like the others, without the page knowing its name.
  await p.route('**/api/rights', async (r) => {
    const response = await r.fetch();
    await r.fulfill({ response, json: [...(await response.json()), { id: 'example.later', label: 'Späteres Recht', organizer: true }] });
  });
  let sent;
  await p.route('**/api/groups/*', (r) => {
    sent = r.request().postDataJSON();
    return r.fulfill({ json: {} });
  });
  await p.reload();
  await card.getByRole('button', { name: 'Bearbeiten' }).click();
  await tick('Späteres Recht');
  await p.getByRole('button', { name: 'Speichern', exact: true }).click();
  await p.getByRole('dialog').waitFor({ state: 'detached' });
  assert.deepEqual(sent.rights.toSorted(), ['example.later', 'orders.view', 'payments.manage']);
  await p.context().close();
}
for (const view of VIEWS) {
  for (const scheme of ['light', 'dark']) {
    const p = await open(view, scheme);
    await signIn(p);
    await go(p, view, 'Gruppen');
    const card = p.getByRole('listitem').filter({ has: p.getByRole('heading', { name: 'Kasse Beispielhausen' }) });
    await card.scrollIntoViewIfNeeded();
    await shot(p, `group-organizer-saved-${view.name}-${scheme}`);
    await card.getByRole('button', { name: 'Bearbeiten' }).click();
    await p.getByRole('dialog').getByLabel('Bestellungen ansehen', { exact: true }).waitFor();
    await shot(p, `group-organizer-edit-${view.name}-${scheme}`);
    await p.keyboard.press('Escape');
    await p.getByRole('dialog').waitFor({ state: 'detached' });

    await p.getByRole('button', { name: 'Neue Gruppe' }).click();
    await p.getByLabel('Gilt für').selectOption({ label: 'nur Verein Beispielhausen' });
    await p.waitForFunction(() => !document.getAnimations().some((a) => a.effect.target.closest('[data-slot="dialog-content"]')));
    await shot(p, `group-new-scope-${view.name}-${scheme}`);

    // The page without groups, while they load and when they cannot be loaded.
    await p.route('**/api/groups', (r) => r.fulfill({ json: [] }));
    await p.reload();
    await p.getByText('Es gibt noch keine Gruppe.').waitFor();
    await shot(p, `groups-empty-${view.name}-${scheme}`);
    await p.unroute('**/api/groups');
    let release;
    const held = new Promise((resolve) => (release = resolve));
    await p.route('**/api/groups', async (r) => {
      await held;
      await r.abort();
    });
    await p.reload();
    await p.getByRole('heading', { level: 1, name: 'Gruppen' }).waitFor();
    await p.locator('main [data-printer]').waitFor();
    await shot(p, `groups-loading-${view.name}-${scheme}`);
    release();
    await p.getByRole('alert').getByRole('button', { name: 'Erneut versuchen' }).waitFor();
    await shot(p, `groups-error-${view.name}-${scheme}`);
    await p.context().close();
  }
}

const shown = (p) => p.locator('[data-tile]').evaluateAll((all) => all.map((e) => e.dataset.tile));
const width = async (locator) => (await locator.boundingBox()).width;

// Each person puts the tiles in order and sizes them; the overview shows the same.
async function checkArrange(p, tile) {
  const all = ['sold', 'remaining', 'comparison', 'free', 'open', 'paid'];
  const arrange = () => p.getByRole('button', { name: 'Kacheln anpassen' }).click();
  const press = (name) => p.getByRole('button', { name, exact: true }).click();
  const save = async () => {
    await press('Speichern');
    await p.getByRole('button', { name: 'Kacheln anpassen' }).waitFor();
  };
  await arrange();
  // Dragged by its handle to the front.
  const from = await p.locator('[data-tile="paid"] [data-drag]').boundingBox();
  const to = await tile('sold').boundingBox();
  await p.mouse.move(from.x + from.width / 2, from.y + from.height / 2);
  await p.mouse.down();
  await p.mouse.move(to.x + to.width / 2, to.y + to.height / 2, { steps: 12 });
  await p.mouse.up();
  assert.deepEqual(await shown(p), ['paid', 'sold', 'remaining', 'comparison', 'free', 'open']);
  // The same with buttons, for the keyboard.
  await p.getByRole('button', { name: 'Restzeit nach vorne', exact: true }).focus();
  await p.keyboard.press('Enter');
  assert.deepEqual(await shown(p), ['paid', 'remaining', 'sold', 'comparison', 'free', 'open']);
  await press('Verkaufte Karten breiter');
  assert.ok((await width(tile('sold'))) > 1.8 * (await width(tile('paid'))), 'the wide tile takes two places');
  await press('Freie Plätze ausblenden');
  await shot(p, 'reports-arrange-changed-desktop-light');

  // Leaving with an unsaved order asks first.
  await p.getByRole('navigation').getByRole('link', { name: 'Übersicht' }).click();
  await p.getByRole('dialog').getByText('Eingaben verwerfen?').waitFor();
  await p.getByRole('dialog').getByRole('button', { name: 'Abbrechen' }).click();
  await save();
  const chosen = ['paid', 'remaining', 'sold', 'comparison', 'open'];
  assert.deepEqual(await shown(p), chosen);
  await p.reload();
  await tile('sold').and(p.locator('[data-wide]')).waitFor();
  assert.deepEqual(await shown(p), chosen);
  await go(p, VIEWS[0], 'Übersicht');
  await tile('sold').and(p.locator('[data-wide]')).waitFor();
  assert.deepEqual(await shown(p), chosen);

  // "Abbrechen" throws the changes away.
  await go(p, VIEWS[0], 'Auswertungen');
  await arrange();
  await press('Verkaufte Karten schmaler');
  await press('Verkaufte Karten ausblenden');
  await press('Abbrechen');
  assert.deepEqual(await shown(p), chosen);
  assert.equal(await p.locator('[data-tile="sold"][data-wide]').count(), 1);

  // Back to every tile in the usual order, with one wide one for the pictures.
  await arrange();
  await press('Freie Plätze einblenden');
  await press('Verkaufte Karten nach vorne');
  await press('Verkaufte Karten nach vorne');
  for (let i = 0; i < 3; i++) await press('Bezahlte Bestellungen nach hinten');
  const last = async () => (await shown(p)).indexOf('paid') === 5;
  while (!(await last())) await press('Bezahlte Bestellungen nach hinten');
  while ((await shown(p)).indexOf('free') !== 3) await press('Freie Plätze nach vorne');
  assert.deepEqual(await shown(p), all);
  await press('Bezahlte Bestellungen breiter');
  await save();
  assert.deepEqual(await shown(p), all);
}

/** On a phone a tile is dragged with the finger; the page must not scroll away instead. */
async function checkTouchDrag() {
  const context = await browser.newContext({ viewport: PHONE.viewport, locale: 'de-DE', hasTouch: true, isMobile: true });
  const p = await context.newPage();
  p.on('pageerror', (e) => problems.push(e.message));
  await signIn(p);
  await go(p, PHONE, 'Auswertungen');
  await p.getByRole('button', { name: 'Kacheln anpassen' }).click();
  const handle = p.locator('[data-tile="free"] [data-drag]');
  await handle.evaluate((e) => e.scrollIntoView({ block: 'center' }));
  await p.waitForTimeout(300);
  const middle = async (locator) => {
    const box = await locator.boundingBox();
    return { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  };
  const from = await middle(handle);
  const to = await middle(p.locator('[data-tile="remaining"]'));
  const touch = await context.newCDPSession(p);
  const send = (type, point) => touch.send('Input.dispatchTouchEvent', { type, touchPoints: point ? [point] : [] });
  await send('touchStart', from);
  for (let i = 1; i <= 12; i++) await send('touchMove', { x: from.x + ((to.x - from.x) * i) / 12, y: from.y + ((to.y - from.y) * i) / 12 });
  await send('touchEnd');
  assert.deepEqual(await shown(p), ['sold', 'free', 'remaining', 'comparison', 'open', 'paid'], 'dragged with the finger');
  await p.getByRole('button', { name: 'Abbrechen', exact: true }).click();
  await context.close();
}

/** Where the marked parts of the page are. */
const places = (p, selectors) =>
  p.evaluate(
    (list) =>
      list.map((selector) =>
        [...document.querySelectorAll(selector)].map((e) => {
          const r = e.getBoundingClientRect();
          return [r.x, r.y, r.width, r.height].map(Math.round);
        }),
      ),
    selectors,
  );

/** The placeholder has the shape of the page: nothing moves when the figures arrive. */
async function loadsWithoutJumping(q, name, path, parts) {
  let release;
  const held = new Promise((resolve) => (release = resolve));
  await q.route(path, async (r) => {
    await held;
    await r.continue();
  });
  await q.reload();
  await q.locator(`${parts[0][0]}:visible`).first().waitFor();
  await q.locator('main [data-printer]').first().waitFor();
  await q.evaluate(() => document.fonts.ready);
  // Let the page finish rising before anything is measured.
  await q.waitForTimeout(400);
  const before = await places(q, parts.map((part) => part[0]));
  release();
  await q.locator('[data-tile]').first().waitFor();
  await q.waitForTimeout(400);
  const after = await places(q, parts.map((part) => part[1]));
  await q.unroute(path);
  const moved = [];
  after.forEach((boxes, i) => {
    const [, part, only] = parts[i];
    assert.equal(before[i].length, boxes.length, `${name}: ${part} count`);
    boxes.forEach((box, n) => {
      // The height of the last part may differ; nothing lies below it on the screen.
      const compared = only === 'top' ? 3 : 4;
      if (box.slice(0, compared).some((value, k) => Math.abs(value - before[i][n][k]) > 2)) moved.push(`${part} #${n}: ${before[i][n]} -> ${box}`);
    });
  });
  assert.deepEqual(moved, [], `${name}: moved when the figures arrived`);
}

// Sales figures: tiles, curve and comparison, the person's own tiles, a campaign link and the weekly report.
async function checkReports() {
  const p = await open(VIEWS[0], 'light');
  await signIn(p);
  const { csrf } = await (await p.request.get(`${BASE_URL}/api/me`)).json();
  const send = async (path, data) => {
    const r = await p.request.post(`${BASE_URL}/api${path}`, { data, headers: { 'x-csrf-token': csrf } });
    assert.ok(r.ok(), `${path}: ${await r.text()}`);
    return r.json();
  };
  for (const name of ['Winterforum 2026', 'Winterforum 2027']) {
    const { id } = await send('/events', {
      organizer_id: 1,
      name,
      starts_at: '2027-11-20T09:00',
      location: 'Stadthalle Beispielstadt',
      ticket_types: [{ name: 'Teilnahmekarte', price_cents: 4900, capacity: 60 }],
    });
    await send(`/events/${id}/publish`, {});
  }
  const history = (...args) => execFileSync('cargo', ['run', '--quiet', '--example', 'sales_history', '--', ...args], { stdio: 'inherit' });
  history('Winterforum 2026', '-300', '84:3,77:5,70:4,63:2,56:6,49:3,42:5,35:4,28:2,21:5,14:3,7:4,3:2,1:3');
  history('Winterforum 2027', '24', '80:2,73:4,66:5,58:6,51:4,44:5,37:3,31:6,27:4,25:3');

  await p.reload();
  await go(p, VIEWS[0], 'Auswertungen');
  await p.getByRole('heading', { name: 'Verkauf im Vergleich' }).waitFor();
  const chosen = (label) => p.getByLabel(label, { exact: true }).evaluate((e) => e.selectedOptions[0].textContent.trim());
  assert.match(await chosen('Veranstaltung'), /^Winterforum 2027/, 'the next event comes first');
  assert.match(await chosen('Vergleichen mit'), /^Winterforum 2026/);
  const tile = (id) => p.locator(`[data-tile="${id}"]`);
  assert.match(await tile('sold').innerText(), /42\s*von 60/);
  assert.match(await tile('remaining').innerText(), /Noch 24 Tage/);
  // 42 now, 34 at the same time a year before.
  assert.match(await tile('comparison').innerText(), /\+8[\s\S]*Winterforum 2026 hatte zur gleichen Zeit 34/);
  assert.match(await tile('free').innerText(), /18/);
  // The tile counts the paid orders; their amount stands below.
  assert.match(await tile('paid').innerText(), /Bezahlte Bestellungen\s+5\s+zusammen 882,00\s€/);
  const curve = p.getByRole('img', { name: /Verkaufskurve: Winterforum 2027 steht bei 42 Karten/ });
  await curve.focus();
  await p.keyboard.press('ArrowLeft');
  await p.getByRole('status').filter({ hasText: '25 Tage vorher' }).waitFor();
  await shot(p, 'reports-curve-keyboard-desktop-light');
  await curve.hover({ position: { x: 300, y: 100 } });
  await p.getByRole('status').filter({ hasText: 'vorher' }).waitFor();
  await shot(p, 'reports-curve-pointer-desktop-light');
  await p.getByText('Als Tabelle ansehen').click();
  const row = p.getByRole('row').filter({ has: p.getByRole('rowheader', { name: '56 Tage vorher', exact: true }) });
  assert.deepEqual(await row.getByRole('cell').allInnerTexts(), ['17', '20']);
  await p.getByText('Als Tabelle ansehen').click();
  await p.getByLabel('Vergleichen mit', { exact: true }).selectOption({ label: 'ohne Vergleich' });
  await tile('comparison').getByText('Ohne Vergleich').waitFor();
  await p.reload();
  await p.getByRole('heading', { name: 'Verkauf im Vergleich' }).waitFor();

  // A campaign link: a guest orders through it, without any cookie.
  await p.getByRole('button', { name: 'Neuer Link' }).click();
  await p.getByRole('button', { name: 'Link erstellen' }).click();
  await p.getByRole('dialog').getByText(/Name/).first().waitFor();
  await p.getByLabel('Wofür?').fill('Newsletter Januar');
  await p.getByRole('button', { name: 'Link erstellen' }).click();
  const links = p.getByRole('list', { name: 'Kampagnen-Links' });
  const url = await links.locator('p[id^="link-"]').innerText();
  assert.match(url, /\?k=[a-z0-9]{8}$/);
  const buyer = await open(PHONE, 'light');
  await buyer.goto(url);
  await buyer.getByRole('button', { name: 'Eine Teilnahmekarte mehr' }).click();
  await buyer.getByRole('button', { name: 'Weiter' }).click();
  await buyer.getByLabel('Name', { exact: true }).fill('Toni Muster');
  await buyer.getByLabel('E-Mail', { exact: true }).fill('toni@example.test');
  await buyer.getByRole('button', { name: 'Zahlungspflichtig bestellen' }).click();
  await buyer.getByRole('heading', { level: 1, name: 'Danke, Ihre Plätze sind reserviert' }).waitFor({ timeout: 60000 });
  assert.deepEqual(await buyer.context().cookies(), [], 'the shop sets no cookie');
  await buyer.context().close();
  await p.reload();
  await links.getByText('1 Karte', { exact: true }).waitFor();
  assert.match(await links.innerText(), /1 Bestellung · 49,00\s€/);
  await p.getByText('Ohne Link bestellt: 42 Karten').waitFor();
  assert.match(await tile('sold').innerText(), /43\s*von 60/);
  await p.context().grantPermissions(['clipboard-read', 'clipboard-write']);
  // The button is named by what it says, before and after.
  await p.getByRole('button', { name: /^Link kopieren.*Newsletter Januar/ }).click();
  assert.equal(await p.evaluate(() => navigator.clipboard.readText()), url);
  await p.getByRole('button', { name: /^Kopiert.*Newsletter Januar/ }).waitFor();
  // A link is renamed without losing its count.
  await p.getByRole('button', { name: /Newsletter Januar.*umbenennen/ }).click();
  await p.getByLabel('Wofür?').fill('Newsletter Februar');
  await shot(p, 'reports-rename-link-desktop-light');
  await p.getByRole('button', { name: 'Speichern' }).click();
  await links.getByText('Newsletter Februar', { exact: true }).waitFor();
  assert.equal(await links.locator('p[id^="link-"]').innerText(), url);
  await links.getByText('1 Karte', { exact: true }).waitFor();

  // The weekly report is off until switched on.
  const weekly = p.getByRole('switch', { name: /Montags per E-Mail/ });
  assert.equal(await weekly.getAttribute('aria-checked'), 'false');
  // Reloading before the answer is there would cancel the save.
  const saved = p.waitForResponse((r) => r.url().endsWith('/api/reports/weekly') && r.request().method() === 'PUT');
  await weekly.click();
  assert.equal((await saved).status(), 200);
  await p.reload();
  await p.locator('#weekly[aria-checked="true"]').waitFor();

  await checkArrange(p, tile);
  await p.context().close();

  for (const view of VIEWS) {
    for (const scheme of ['light', 'dark']) {
      const suffix = `${view.name}-${scheme}`;
      const q = await open(view, scheme);
      await signIn(q);
      await q.locator('[data-tile="sold"]').waitFor();
      await shot(q, `overview-figures-${suffix}`);
      await loadsWithoutJumping(q, `overview-${suffix}`, '**/api/reports?*', [
        ['[data-skeleton="tile"]', '[data-tile]'],
        ['[data-status]', '[data-status]', 'top'],
      ]);
      await go(q, view, 'Auswertungen');
      await q.locator('[data-current]').waitFor();
      await shot(q, `reports-${suffix}`);
      await loadsWithoutJumping(q, `reports-${suffix}`, '**/api/reports?*', [
        ['[data-skeleton="tile"]', '[data-tile]'],
        ['[data-skeleton="pick"]', '[data-pick]'],
        ['[data-skeleton="chart"]', '[data-chart]', 'top'],
      ]);
      await q.getByRole('button', { name: 'Kacheln anpassen' }).click();
      await q.locator('[data-drag]').first().waitFor();
      await shot(q, `reports-arrange-${suffix}`);
      await q.screenshot({ path: `${SHOTS}/reports-arrange-full-${suffix}.png`, fullPage: true, animations: 'disabled' });
      if (view.name === 'mobile') await readableLarge(q, `reports-arrange-large-text-${suffix}`);
      await q.getByRole('button', { name: 'Abbrechen', exact: true }).click();
      await q.screenshot({ path: `${SHOTS}/reports-full-${suffix}.png`, fullPage: true, animations: 'disabled' });
      await q.getByRole('button', { name: 'Link „Newsletter Februar“ löschen' }).click();
      await q.getByRole('dialog').waitFor();
      await q.waitForFunction(() => !document.getAnimations().some((a) => a.effect.target.closest('[data-slot="dialog-content"]')));
      await shot(q, `reports-delete-link-${suffix}`);
      await q.keyboard.press('Escape');
      await q.getByRole('dialog').waitFor({ state: 'detached' });
      if (view.name === 'mobile') await readableLarge(q, `reports-large-text-${suffix}`);
      let release;
      const held = new Promise((resolve) => (release = resolve));
      await q.route('**/api/reports?*', async (r) => {
        await held;
        await r.abort();
      });
      await q.reload();
      await q.getByRole('heading', { level: 1, name: 'Auswertungen' }).waitFor();
      await q.locator('main [data-printer]').waitFor();
      await shot(q, `reports-loading-${suffix}`);
      release();
      await q.getByRole('alert').getByRole('button', { name: 'Erneut versuchen' }).waitFor();
      await shot(q, `reports-error-${suffix}`);
      await q.unroute('**/api/reports?*');
      await q.getByRole('button', { name: 'Erneut versuchen' }).click();
      await q.locator('[data-current]').waitFor();
      await q.context().close();
    }
  }
}
await checkReports();
await checkTouchDrag();

// Customer accounts: a group with its own price, a guest who later signs in, cards, a passkey, a company.
{
  const staff = await open(VIEWS[0], 'light');
  await staff.addInitScript(() => localStorage.setItem('bestix-organizer', '1'));
  await signIn(staff);
  const admin = (path, method = 'GET', body) =>
    staff.evaluate(
      async ([path, method, body]) => {
        const me = await (await fetch('/api/me')).json();
        const r = await fetch(`/api${path}`, {
          method,
          headers: { 'content-type': 'application/json', 'x-csrf-token': me.csrf },
          body: method === 'GET' ? undefined : JSON.stringify(body ?? {}),
        });
        const data = await r.json();
        if (!r.ok) throw new Error(`${path}: ${data.error}`);
        return data;
      },
      [path, method, body],
    );
  const { id: eventId } = await admin('/events', 'POST', {
    organizer_id: 1, name: 'Jahrestagung 2027', starts_at: '2027-11-12T09:00', location: 'Stadthalle Beispielstadt',
    ticket_types: [{ name: 'Teilnahmekarte', price_cents: 12900 }, { name: 'Gastkarte', price_cents: 0 }],
  });
  await admin(`/events/${eventId}/publish`, 'POST');
  const shopUrl = (await admin('/organizers/1/shop')).shop_url;
  const shop = shopUrl.includes('#') ? shopUrl : `${shopUrl}#`;

  /** The pages of one signed-in browser in every size and scheme. */
  async function everywhere(from, route, name, ready) {
    for (const view of VIEWS)
      for (const scheme of ['light', 'dark']) {
        const p = await open(view, scheme);
        await p.context().addCookies(await from.context().cookies());
        await p.goto(`${shop}${route}`);
        await ready(p);
        await shot(p, `${name}-${view.name}-${scheme}`);
        await p.screenshot({ path: `${SHOTS}/${name}-full-${view.name}-${scheme}.png`, fullPage: true, animations: 'disabled' });
        await p.context().close();
      }
  }

  // The organizer creates a group with its price and names a member.
  await go(staff, VIEWS[0], 'Kundengruppen');
  await staff.getByText('Es gibt noch keine Kundengruppe.').waitFor();
  await shot(staff, 'customer-groups-empty-desktop-light');
  await staff.getByRole('button', { name: 'Neue Kundengruppe' }).click();
  await staff.getByLabel('Name').fill('Mitglieder');
  await staff.getByRole('button', { name: 'Speichern', exact: true }).click();
  await staff.getByRole('heading', { level: 2, name: 'Mitglieder' }).waitFor();
  await staff.getByLabel('E-Mail-Adresse der Person').fill('robin.neu@example.test');
  await staff.getByRole('button', { name: 'Hinzufügen' }).click();
  await staff.getByText('noch nicht angemeldet').waitFor();
  const tagung = staff.getByRole('group', { name: /Jahrestagung 2027/ });
  await tagung.getByLabel(/Teilnahmekarte/).fill('neunundneunzig');
  await staff.getByRole('button', { name: 'Preise speichern' }).click();
  await staff.getByText('ist kein Preis').waitFor();
  await tagung.getByLabel(/Teilnahmekarte/).fill('99');
  await staff.getByRole('button', { name: 'Preise speichern' }).click();
  await staff.getByText('Preise gespeichert.').waitFor();
  for (const view of VIEWS)
    for (const scheme of ['light', 'dark']) {
      await staff.setViewportSize(view.viewport);
      await staff.emulateMedia({ colorScheme: scheme });
      await staff.screenshot({ path: `${SHOTS}/customer-groups-full-${view.name}-${scheme}.png`, fullPage: true, animations: 'disabled' });
      await shot(staff, `customer-groups-${view.name}-${scheme}`);
    }

  // First an order as a guest, at the regular price.
  const robin = await open(VIEWS[1], 'light');
  // Robin orders from an address of their own (the run is a trusted proxy): the orders of the sections above
  // have used up what one address may place in a quarter of an hour.
  await robin.context().setExtraHTTPHeaders({ 'x-forwarded-for': '192.0.2.10' });
  const orderOnPage = async (p, ticket) => {
    await p.goto(`${shop}/event/${eventId}`);
    await p.getByRole('button', { name: `Eine ${ticket} mehr` }).click();
    await p.getByRole('button', { name: 'Weiter' }).click();
    await p.getByRole('heading', { level: 1, name: 'Ihre Angaben' }).waitFor();
  };
  const send = async (p, button = 'Zahlungspflichtig bestellen') => {
    await p.getByRole('button', { name: button }).click();
    await p.getByRole('heading', { level: 2, name: 'So geht es weiter' }).waitFor({ timeout: 60000 });
  };
  await orderOnPage(robin, 'Teilnahmekarte');
  await robin.getByText('Sie haben ein Konto?').waitFor();
  await robin.getByLabel('Name', { exact: true }).fill('Robin Neu');
  await robin.getByLabel('E-Mail', { exact: true }).fill('robin.neu@example.test');
  await send(robin);

  // Signing in: by the code from the mail.
  await robin.goto(`${shop}/account`);
  await robin.getByRole('heading', { level: 1, name: 'Anmelden' }).waitFor();
  await shopShot(robin, 'account-sign-in-mobile-light');
  await robin.getByRole('button', { name: 'E-Mail zum Anmelden senden' }).click();
  await robin.getByText('Bitte geben Sie eine E-Mail-Adresse an').waitFor();
  const before = mails.received.length;
  await robin.getByLabel('E-Mail', { exact: true }).fill('robin.neu@example.test');
  await robin.getByRole('button', { name: 'E-Mail zum Anmelden senden' }).click();
  await robin.getByRole('heading', { level: 1, name: 'Schauen Sie in Ihr Postfach' }).waitFor();
  await shopShot(robin, 'account-check-mail-mobile-light');
  const signInMail = await mails.find((m) => m.to.includes('robin.neu@') && m.text.includes('account/login/'), before);
  const code = signInMail.text.match(/\b\d{6}\b/)[0];
  await robin.getByLabel('Code aus der E-Mail').fill(code === '000000' ? '111111' : '000000');
  await robin.getByRole('button', { name: 'Anmelden', exact: true }).click();
  await robin.getByText('Der Code passt nicht').waitFor();
  await shopShot(robin, 'account-wrong-code-mobile-light');
  await robin.getByLabel('Code aus der E-Mail').fill(code);
  await robin.getByRole('button', { name: 'Anmelden', exact: true }).click();
  // The guest order of this address is there now, with what is still to be paid.
  await robin.getByRole('heading', { level: 2, name: 'Offene Zahlungen' }).waitFor();
  await robin.getByText('DE02 1203 0000 0000 2020 51').waitFor();
  await robin.getByText('Mitglieder').waitFor();

  // Signed in, the member sees and pays the group's price; a free card is there at once, as a PDF.
  await robin.goto(`${shop}/event/${eventId}`);
  await robin.getByText('Ihr Preis, sonst 129,00 €').waitFor();
  await shopShot(robin, 'account-own-price-mobile-light');
  await orderOnPage(robin, 'Teilnahmekarte');
  await robin.getByText('Angemeldet als').waitFor();
  assert.equal(await robin.getByLabel('E-Mail', { exact: true }).count(), 0);
  // A fresh account knows no name yet; this order fills the profile.
  await robin.getByLabel('Name', { exact: true }).fill('Robin Neu');
  await send(robin);
  await robin.getByText('99,00 €').first().waitFor();
  await orderOnPage(robin, 'Gastkarte');
  await send(robin, 'Verbindlich anmelden');
  await robin.goto(`${shop}/account`);
  const [download] = await Promise.all([
    robin.waitForEvent('download'),
    robin.getByRole('link', { name: 'Karten als PDF' }).click(),
  ]);
  await download.saveAs(`${SHOTS}/account-cards.pdf`);
  assert.equal(readFileSync(`${SHOTS}/account-cards.pdf`).subarray(0, 4).toString(), '%PDF');
  await everywhere(robin, '/account', 'account-orders', (p) => p.getByRole('heading', { level: 2, name: 'Rechnungen' }).waitFor());

  // Own data and a passkey.
  await robin.goto(`${shop}/account/data`);
  await robin.getByLabel('Name', { exact: true }).fill('Robin Neu');
  await robin.getByRole('checkbox', { name: /Neuigkeiten/ }).click();
  await robin.getByRole('button', { name: 'Speichern', exact: true }).click();
  await robin.getByText('Gespeichert.').waitFor();
  const device = await robin.context().newCDPSession(robin);
  await device.send('WebAuthn.enable');
  await device.send('WebAuthn.addVirtualAuthenticator', {
    options: { protocol: 'ctap2', transport: 'internal', hasResidentKey: true, hasUserVerification: true, isUserVerified: true, automaticPresenceSimulation: true },
  });
  await robin.getByLabel(/Name für den Passkey/).fill('Handy');
  await robin.getByRole('button', { name: 'Passkey hinzufügen' }).click();
  await robin.getByRole('button', { name: 'Passkey Handy entfernen' }).waitFor();
  await everywhere(robin, '/account/data', 'account-data', (p) => p.getByRole('heading', { level: 2, name: 'Meine Daten' }).waitFor());
  await robin.getByRole('button', { name: 'Abmelden' }).click();
  await robin.getByRole('heading', { level: 1, name: 'Veranstaltungen' }).waitFor();
  await robin.goto(`${shop}/account`);
  await robin.getByRole('button', { name: 'Mit Passkey anmelden' }).click();
  await robin.getByRole('heading', { level: 2, name: 'Bestellungen und Karten' }).waitFor();

  // A company: Robin sets it up and invites Kim, who accepts and sees what the company orders.
  await robin.goto(`${shop}/account/company`);
  await robin.getByRole('button', { name: 'Firmenkonto anlegen' }).click();
  await robin.getByLabel('Name der Firma').fill('Beispiel GmbH');
  await robin.getByRole('button', { name: 'Speichern', exact: true }).click();
  await robin.getByRole('dialog').getByText('Bitte geben Sie Straße').waitFor();
  await robin.getByLabel('Straße und Hausnummer').fill('Firmenweg 5');
  await robin.getByLabel('Postleitzahl').fill('54321');
  await robin.getByLabel('Ort', { exact: true }).fill('Musterdorf');
  await shot(robin, 'account-company-new-mobile-light');
  await robin.getByRole('button', { name: 'Speichern', exact: true }).click();
  await robin.getByRole('heading', { level: 2, name: 'Beispiel GmbH' }).waitFor();
  const invited = mails.received.length;
  await robin.getByRole('button', { name: 'Person einladen' }).click();
  await robin.getByLabel('E-Mail', { exact: true }).fill('kim.neu@example.test');
  await robin.getByRole('button', { name: 'Einladung senden' }).click();
  await robin.getByText('Die Einladung an kim.neu@example.test ist unterwegs.').waitFor();
  await mails.find((m) => m.to.includes('kim.neu@') && m.text.includes('Beispiel GmbH'), invited);
  await everywhere(robin, '/account/company', 'account-company', (p) => p.getByRole('heading', { level: 2, name: 'Beispiel GmbH' }).waitFor());

  // Kim signs in with the link from the mail.
  const kim = await open(VIEWS[0], 'light');
  await kim.goto(`${shop}/account`);
  const asked = mails.received.length;
  await kim.getByLabel('E-Mail', { exact: true }).fill('kim.neu@example.test');
  await kim.getByRole('button', { name: 'E-Mail zum Anmelden senden' }).click();
  await kim.getByRole('heading', { level: 1, name: 'Schauen Sie in Ihr Postfach' }).waitFor();
  const kimMail = await mails.find((m) => m.to.includes('kim.neu@') && m.text.includes('account/login/'), asked);
  const link = kimMail.text.match(/https?:\/\/\S+account\/login\/[\w-]+/)[0];
  await kim.goto(link);
  await shot(kim, 'account-link-desktop-light');
  await kim.getByRole('button', { name: 'Jetzt anmelden' }).click();
  await kim.getByText('Noch keine Bestellung').waitFor();
  await shot(kim, 'account-orders-empty-desktop-light');
  await kim.goto(link);
  await kim.reload();
  await kim.getByRole('button', { name: 'Jetzt anmelden' }).click();
  await kim.getByText('abgelaufen oder wurde schon benutzt').waitFor();
  await shot(kim, 'account-link-used-desktop-light');
  await kim.goto(`${shop}/account/company`);
  await kim.getByRole('heading', { level: 2, name: 'Einladung: Beispiel GmbH' }).waitFor();
  await shot(kim, 'account-invitation-desktop-light');
  await kim.getByRole('button', { name: 'Annehmen' }).click();
  await kim.getByText('Sie gehören jetzt zu Beispiel GmbH.').waitFor();

  // An order for the company: billed to it, and every member sees it.
  await orderOnPage(robin, 'Teilnahmekarte');
  await robin.getByLabel('Für wen bestellen Sie?').selectOption({ label: 'Beispiel GmbH' });
  await robin.getByText('Die Rechnung geht an Beispiel GmbH, Firmenweg 5').waitFor();
  assert.equal(await robin.getByLabel('Straße und Hausnummer').count(), 0);
  await shopShot(robin, 'account-company-checkout-mobile-light');
  await send(robin);
  await kim.goto(`${shop}/account`);
  await kim.getByText('Für Beispiel GmbH').waitFor();
  assert.equal(await kim.getByRole('heading', { level: 3, name: 'Jahrestagung 2027' }).count(), 1, 'only the company order');

  // Loading and failing.
  await kim.route('**/account/orders', (r) => r.abort());
  await kim.reload();
  await kim.getByRole('button', { name: 'Erneut versuchen' }).waitFor();
  await shot(kim, 'account-orders-error-desktop-light');
  await kim.unroute('**/account/orders');

  // With large text nothing of the account is cut off.
  for (const [route, name] of [['/account', 'account-orders'], ['/account/data', 'account-data'], ['/account/company', 'account-company']]) {
    await robin.goto(`${shop}${route}`);
    await robin.getByRole('navigation', { name: 'Mein Konto' }).waitFor();
    await robin.locator('main [data-slot="card"]').first().waitFor();
    await readableLarge(robin, `${name}-large-text-mobile-light`);
  }

  // Deleting the account.
  await robin.goto(`${shop}/account/data`);
  await robin.getByRole('button', { name: 'Konto löschen' }).click();
  await shot(robin, 'account-delete-mobile-light');
  await robin.getByRole('dialog').getByRole('button', { name: 'Konto löschen' }).click();
  await robin.getByRole('link', { name: 'Anmelden' }).waitFor();

  // Findings of the acceptance. Each is checked on its own and all that fail are reported together.
  const findings = [];
  const check = async (name, fn) => {
    try {
      await fn();
    } catch (e) {
      findings.push(`${name}: ${e.message.split('\n')[0]}`);
    }
  };
  const lee = await open(VIEWS[1], 'light');
  await lee.context().setExtraHTTPHeaders({ 'x-forwarded-for': '192.0.2.11' });
  lee.setDefaultTimeout(6000);
  const place = async (ticket, button, news = false) => {
    await orderOnPage(lee, ticket);
    await lee.getByLabel('Name', { exact: true }).fill('Lee Neu');
    const email = lee.getByLabel('E-Mail', { exact: true });
    if (await email.count()) await email.fill('lee.neu@example.test');
    if (news) await lee.getByRole('checkbox', { name: /Neuigkeiten/ }).click();
    await send(lee, button);
  };
  const visibleWord = async () => {
    const box = await lee.locator('header').getByText('Anmelden', { exact: true }).boundingBox();
    assert.ok(box && box.width > 30, 'the word is not to be seen');
    assert.ok((await lee.locator('header').boundingBox()).height <= 72, 'the header takes two lines');
  };

  await check('4 free card', async () => {
    await place('Gastkarte', 'Verbindlich anmelden', true);
    await lee.getByText('Ihre Karten liegen als PDF in Ihrem Konto').waitFor();
    await lee.getByRole('link', { name: 'Zum Konto' }).waitFor();
    assert.equal(await lee.getByText(/Karten per E-Mail an/).count(), 0);
    await shot(lee, 'account-confirmation-free-mobile-light');
  });
  await check('4 reserved', async () => {
    await place('Teilnahmekarte');
    await lee.getByText('können Sie Ihre Karten als PDF in Ihrem Konto laden').waitFor();
    assert.equal(await lee.getByText(/Karten per E-Mail an/).count(), 0);
  });
  await check('header word', async () => {
    await lee.goto(`${shop}/`);
    await lee.getByRole('heading', { level: 1, name: 'Veranstaltungen' }).waitFor();
    await visibleWord();
    // A page below the front also carries the way back, next to the name and the word.
    await lee.goto(`${shop}/account`);
    await lee.getByRole('heading', { level: 1, name: 'Anmelden' }).waitFor();
    await headerWhole(lee, 'account sign in');
  });
  await check('3 account not loading', async () => {
    const whoAmI = (url) => url.pathname === '/api/shop/1/account';
    await lee.route(whoAmI, (r) => r.abort());
    await lee.goto(`${shop}/account`);
    await lee.reload();
    try {
      await lee.getByRole('button', { name: 'Erneut versuchen' }).waitFor();
      assert.equal(await lee.getByText('Wird geladen').count(), 0);
      await shot(lee, 'account-load-error-mobile-light');
    } finally {
      await lee.unroute(whoAmI);
    }
    await lee.getByRole('button', { name: 'Erneut versuchen' }).click();
    await lee.getByRole('heading', { level: 1, name: 'Anmelden' }).waitFor();
  });

  const signInByLink = async (page, address) => {
    await page.goto(`${shop}/account`);
    await page.reload();
    const from = mails.received.length;
    await page.getByLabel('E-Mail', { exact: true }).fill(address);
    await page.getByRole('button', { name: 'E-Mail zum Anmelden senden' }).click();
    const mail = await mails.find((m) => m.to.includes(address) && m.text.includes('account/login/'), from);
    const link = mail.text.match(/https?:\/\/\S+account\/login\/[\w-]+/)[0];
    await page.goto(link);
    await page.getByRole('button', { name: 'Jetzt anmelden' }).click();
    await page.getByRole('navigation', { name: 'Mein Konto' }).waitFor();
    return link;
  };
  const used = await signInByLink(lee, 'lee.neu@example.test');

  await check('7 orders tell apart', async () => {
    await lee.goto(`${shop}/account`);
    await lee.getByRole('heading', { level: 2, name: 'Rechnungen' }).waitFor();
    const main = await lee.locator('main').innerText();
    const numbered = [...main.matchAll(/^Bestellung Nr\. (\d+) vom \d{1,2}\. \S+ \d{4}/gm)].map((m) => m[1]);
    assert.ok(new Set(numbered).size >= 2, 'orders have no number and date');
    const invoice = main.match(/RE-\d{4}-\d+/)[0];
    assert.ok(main.includes(`Rechnung ${invoice}`), 'the order does not name its invoice');
    assert.match(main, /zu Bestellung Nr\. \d+/);
    await lee.screenshot({ path: `${SHOTS}/account-orders-numbered-full-mobile-light.png`, fullPage: true, animations: 'disabled' });
  });
  await check('1 consent', async () => {
    await lee.goto(`${shop}/account/data`);
    const news = lee.getByRole('checkbox', { name: /Neuigkeiten/ });
    await news.waitFor();
    assert.equal(await news.getAttribute('aria-checked'), 'true');
    await news.click();
    await lee.getByRole('button', { name: 'Speichern', exact: true }).click();
    await lee.getByText('Gespeichert.').waitFor();
    await lee.reload();
    assert.equal(await news.getAttribute('aria-checked'), 'false');
  });
  const dialog = lee.getByRole('dialog');
  const save = dialog.getByRole('button', { name: 'Speichern', exact: true });
  await check('6 company form', async () => {
    await lee.goto(`${shop}/account/company`);
    await lee.getByRole('button', { name: 'Firmenkonto anlegen' }).click();
    await save.click();
    for (const text of ['den Namen der Firma', 'Straße und Hausnummer', 'die Postleitzahl', 'den Ort'])
      await dialog.getByText(`Bitte geben Sie ${text} an.`).waitFor();
    assert.equal(await dialog.locator('input[aria-invalid="true"]').count(), 4);
    assert.equal(await dialog.getByLabel('Name der Firma').evaluate((e) => e === document.activeElement), true);
    await shot(lee, 'account-company-missing-mobile-light');
  });
  await lee.goto(`${shop}/account/company`);
  await lee.reload();
  await lee.getByRole('button', { name: 'Firmenkonto anlegen' }).click();
  await dialog.getByLabel('Name der Firma').fill('Muster KG');
  await dialog.getByLabel('Straße und Hausnummer').fill('Werkweg 2');
  await dialog.getByLabel('Postleitzahl').fill('54321');
  await dialog.getByLabel('Ort', { exact: true }).fill('Musterdorf');
  await check('button says no "Fehler"', async () => {
    await lee.route('**/account/companies', (r) => r.abort());
    try {
      await save.click();
      await dialog.getByText('Keine Verbindung zum Server').waitFor();
      assert.equal(await dialog.locator('button[data-answer="Fehler"]').count(), 0);
    } finally {
      await lee.unroute('**/account/companies');
    }
  });
  await save.click();
  await lee.getByRole('heading', { level: 2, name: 'Muster KG' }).waitFor();
  const invitedFrom = mails.received.length;
  await lee.getByRole('button', { name: 'Person einladen' }).click();
  await lee.getByLabel('E-Mail', { exact: true }).fill('toni.neu@example.test');
  await lee.getByRole('button', { name: 'Einladung senden' }).click();
  await lee.getByText('ist unterwegs.').waitFor();
  await mails.find((m) => m.to.includes('toni.neu@') && m.text.includes('Muster KG'), invitedFrom);
  const leaving = async (says) => {
    await lee.goto(`${shop}/account/company`);
    await lee.reload();
    await lee.getByRole('button', { name: 'Firma verlassen' }).click();
    await dialog.getByText(says).waitFor();
    await dialog.getByRole('button', { name: 'Abbrechen' }).click();
  };
  await check('5 last person leaves', async () => {
    await leaving('Das Firmenkonto wird gelöscht');
    await lee.getByRole('button', { name: 'Firma verlassen' }).click();
    assert.equal(await dialog.getByText('nicht mehr sichtbar').count(), 0);
    await shot(lee, 'account-company-leave-last-mobile-light');
  });
  const toni = await open(VIEWS[1], 'light');
  toni.setDefaultTimeout(6000);
  await signInByLink(toni, 'toni.neu@example.test');
  await check('5 invitation after sign-in', async () => {
    await toni.getByText('Muster KG lädt Sie ein').waitFor();
    await shot(toni, 'account-invited-notice-mobile-light');
    await toni.getByRole('link', { name: 'Einladung ansehen' }).click();
    await toni.getByRole('heading', { level: 2, name: 'Einladung: Muster KG' }).waitFor();
  });
  await toni.goto(`${shop}/account/company`);
  await toni.getByRole('button', { name: 'Annehmen' }).click();
  await toni.getByText('Sie gehören jetzt zu Muster KG.').waitFor();
  await check('5 one of several leaves', () => leaving('nicht mehr sichtbar'));

  await check('used link', async () => {
    await lee.goto(used);
    await lee.reload();
    await lee.getByRole('button', { name: 'Jetzt anmelden' }).click();
    await lee.getByText('abgelaufen oder wurde schon benutzt').waitFor();
    const again = lee.getByRole('link', { name: 'Neue E-Mail anfordern' });
    assert.match(await again.getAttribute('class'), /bg-primary/);
    assert.equal(await lee.getByRole('button', { name: 'Jetzt anmelden' }).count(), 0);
    await shot(lee, 'account-link-used-mobile-light');
  });

  await check('2 unsaved prices', async () => {
    staff.setDefaultTimeout(6000);
    await staff.setViewportSize(VIEWS[0].viewport);
    await staff.emulateMedia({ colorScheme: 'light' });
    await staff.reload();
    const price = staff.getByRole('group', { name: /Jahrestagung 2027/ }).getByLabel(/Gastkarte/);
    await price.fill('5');
    await staff.getByLabel('E-Mail-Adresse der Person').fill('sam.neu@example.test');
    await staff.getByRole('button', { name: 'Hinzufügen' }).click();
    await staff.getByText('gehört jetzt zur Gruppe.').waitFor();
    assert.equal(await price.inputValue(), '5', 'typed price lost when a person was added');
    const away = staff.getByRole('navigation').getByRole('link', { name: 'Veranstaltungen', exact: true });
    await away.click();
    const asked = staff.getByRole('dialog', { name: 'Eingaben verwerfen?' });
    await asked.waitFor();
    await shot(staff, 'customer-groups-unsaved-desktop-light');
    await asked.getByRole('button', { name: 'Abbrechen' }).click();
    assert.equal(await price.inputValue(), '5');
    await staff.getByRole('button', { name: 'Preise speichern' }).click();
    await staff.getByText('Preise gespeichert.').waitFor();
    await away.click();
    await staff.getByRole('heading', { level: 1, name: 'Veranstaltungen' }).waitFor();
  });
  assert.deepEqual(findings, []);
  await lee.context().close();
  await toni.context().close();

  await kim.context().close();
  await robin.context().close();
  await staff.context().close();
}

// A secret event with an early price: set up under "Weitere Einstellungen", reached only through its link.
for (const [view, scheme] of [[VIEWS[0], 'light'], [VIEWS[0], 'dark'], [PHONE, 'light'], [PHONE, 'dark']]) {
  const suffix = `${view.name}-${scheme}`;
  const staff = await open(view, scheme);
  await signIn(staff);
  await go(staff, view, 'Veranstaltungen');
  await staff.getByRole('link', { name: 'Neue Veranstaltung' }).click();
  await staff.getByLabel('Name', { exact: true }).fill(`Vorstandsrunde ${suffix}`);
  await staff.getByLabel('Datum und Uhrzeit').fill('2027-11-05T18:00');
  await staff.getByLabel('Ort', { exact: true }).fill('Forum am Park');
  await staff.getByLabel('Preis in Euro').fill('89');
  await staff.getByText('Weitere Einstellungen').click();
  await staff.getByRole('checkbox', { name: /Geheime Veranstaltung/ }).click();
  await staff.getByLabel('Für Frühbucher (Euro)').fill('69');
  await staff.getByLabel('Gilt bis einschließlich').fill('2027-10-01');
  await staff.getByLabel('Gilt bis einschließlich').scrollIntoViewIfNeeded();
  await shot(staff, `event-more-${suffix}`);
  await staff.getByRole('button', { name: 'Veröffentlichen' }).click();
  await staff.getByRole('button', { name: 'Jetzt veröffentlichen' }).click();
  await staff.getByText('ist veröffentlicht.').waitFor();
  await staff.getByRole('link', { name: new RegExp(`Vorstandsrunde ${suffix}`) }).click();
  await staff.getByText('Sie ist geheim').waitFor();
  const link = await staff.getByRole('link', { name: 'Im Shop ansehen' }).getAttribute('href');
  assert.match(link, /\?code=[\w-]{20}$/);
  await shot(staff, `event-secret-published-${suffix}`);
  const guest = await open(view, scheme);
  await guest.goto(link);
  await guest.getByText('Frühbucher bis 01.10.2027').waitFor();
  await shot(guest, `shop-early-price-${suffix}`);
  // Without the code there is no way in. A fresh visitor: this tab remembers the link it came by.
  const stranger = await open(view, scheme);
  await stranger.goto(link.split('?')[0]);
  await stranger.getByText('Diese Veranstaltung gibt es hier nicht').waitFor();
  await stranger.context().close();
  await staff.context().close();
  await guest.context().close();
}

// An add-on is set under "Weitere Einstellungen" and bought only with a normal ticket.
{
  const staff = await open(VIEWS[0], 'light');
  await signIn(staff);
  await go(staff, VIEWS[0], 'Veranstaltungen');
  await staff.getByRole('link', { name: 'Neue Veranstaltung' }).click();
  await staff.getByLabel('Name', { exact: true }).fill('Zahnerhaltung kompakt');
  await staff.getByLabel('Datum und Uhrzeit').fill('2027-11-12T09:00');
  await staff.getByLabel('Ort', { exact: true }).fill('Forum am Park');
  await staff.getByLabel('Preis in Euro').fill('120');
  await staff.getByRole('button', { name: 'Weitere Kartenart' }).click();
  await staff.getByLabel('Bezeichnung').nth(1).fill('Vortrag Prophylaxe');
  await staff.getByLabel('Preis in Euro').nth(1).fill('30');
  await staff.getByText('Weitere Einstellungen').click();
  await staff.getByRole('checkbox', { name: /Zusatz zur Karte/ }).nth(1).click();
  await staff.getByRole('button', { name: 'Veröffentlichen' }).click();
  await staff.getByRole('button', { name: 'Jetzt veröffentlichen' }).click();
  await staff.getByText('ist veröffentlicht.').waitFor();
  await staff.getByRole('link', { name: /Zahnerhaltung kompakt/ }).click();
  const link = await staff.getByRole('link', { name: 'Im Shop ansehen' }).getAttribute('href');
  for (const [view, scheme] of [[VIEWS[0], 'light'], [PHONE, 'dark']]) {
    const guest = await open(view, scheme);
    await guest.goto(link);
    await guest.getByText('Zusatz: nur mit einer normalen Karte').waitFor();
    await shot(guest, `shop-add-on-${view.name}-${scheme}`);
    await guest.getByRole('button', { name: 'Eine Vortrag Prophylaxe mehr' }).click();
    await guest.getByRole('button', { name: 'Weiter' }).click();
    await guest.getByLabel('Link Ihrer früheren Bestellung').waitFor();
    await shot(guest, `checkout-add-on-${view.name}-${scheme}`);
    await guest.context().close();
  }
  await staff.context().close();
}

await browser.close();
assert.deepEqual(problems, []);
console.log('browser e2e: ok');

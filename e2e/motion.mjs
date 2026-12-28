// The motions of the element catalog: each one starts where it belongs, and none with reduced motion.
import assert from 'node:assert/strict';

// Every CSS animation that starts and every scripted one is noted in the page.
const record = () => {
  window.__motion = [];
  document.addEventListener('animationstart', (e) => window.__motion.push(e.animationName), true);
  const animate = Element.prototype.animate;
  Element.prototype.animate = function (frames, options) {
    window.__motion.push(`script${options?.pseudoElement ?? ''}`);
    const animation = animate.call(this, frames, options);
    if (options?.pseudoElement) window.__mark = animation;
    return animation;
  };
};

export async function checkMotion({ browser, base, shop, password, shots, problems }) {
  for (const reducedMotion of ['no-preference', 'reduce']) {
    const calm = reducedMotion === 'reduce';
    for (const [device, viewport, scheme] of [
      ['desktop', { width: 1280, height: 860 }, 'light'],
      ['mobile', { width: 390, height: 844 }, 'dark'],
    ]) {
      const context = await browser.newContext({ viewport, colorScheme: scheme, reducedMotion, locale: 'de-DE' });
      await context.addInitScript(record);
      const page = await context.newPage();
      page.on('pageerror', (e) => problems.push(e.message));
      const label = `${device}, ${reducedMotion}`;
      // Screens taken while things move, for the picture series on the card.
      const frames = async (name) => {
        if (calm) return;
        for (let i = 0; i < 4; i++) {
          await page.screenshot({ path: `${shots}/motion-${name}-${device}-${i}.png` });
          await page.waitForTimeout(60);
        }
      };
      const moved = async (name, what) => {
        if (!calm) await page.waitForFunction((n) => window.__motion.includes(n), name, { timeout: 3000 }).catch(() => {});
        const all = await page.evaluate(() => window.__motion);
        assert.equal(all.includes(name), !calm, `${label}: ${what} (${name}) in ${JSON.stringify(all)}`);
      };
      const reset = () => page.evaluate(() => (window.__motion = []));
      // Holds the next requests to a path until released.
      const hold = async (path) => {
        let release;
        const held = new Promise((resolve) => (release = resolve));
        await page.route(path, async (route) => {
          await held;
          await route.continue();
        });
        return async () => {
          release();
          await page.unrouteAll({ behavior: 'wait' });
        };
      };
      const open = async (title) => {
        if (device === 'mobile' && !['Übersicht', 'Veranstaltungen'].includes(title))
          await page.getByRole('button', { name: 'Mehr' }).click();
        await page.getByRole('navigation').getByRole('link', { name: title, exact: true }).click();
        await page.getByRole('heading', { level: 1, name: title }).waitFor();
      };

      await page.goto(base);
      await page.getByLabel('E-Mail-Adresse').fill('admin@example.test');
      await page.getByLabel('Passwort', { exact: true }).fill(password);
      // A button that takes time shows the perforation, and its answer when it failed.
      await page.getByLabel('Passwort', { exact: true }).fill('wrong password');
      let release = await hold('**/api/login');
      await reset();
      await page.getByRole('button', { name: 'Anmelden', exact: true }).click();
      await page.locator('button[aria-busy="true"]').waitFor();
      await moved('perforation', 'perforation while the button works');
      await frames('button');
      await release();
      const failed = page.locator('button[data-answer="Fehler"]');
      await failed.waitFor();
      const cover = await failed.evaluate((e) => getComputedStyle(e, '::after').backgroundColor);
      assert.notEqual(cover, 'rgba(0, 0, 0, 0)', `${label}: the answer covers the label`);
      await page.waitForTimeout(250);
      await page.screenshot({ path: `${shots}/motion-answer-${device}-${reducedMotion}.png` });
      await failed.waitFor({ state: 'detached' });
      release = await hold('**/api/login/passkey/challenge');
      await page.getByRole('button', { name: 'Mit Passkey anmelden' }).click();
      await page.locator('button[aria-busy="true"]').waitFor();
      assert.equal(await page.locator('button[aria-busy="true"]').textContent().then((t) => t.trim()), 'Mit Passkey anmelden', `${label}: the passkey button works`);
      await page.route('**/api/login/passkey/challenge', (r) => r.abort());
      await release();
      await page.goto(base);
      await page.getByLabel('E-Mail-Adresse').fill('admin@example.test');
      await page.getByLabel('Passwort', { exact: true }).fill(password);
      await page.getByRole('button', { name: 'Anmelden', exact: true }).click();
      await page.getByText('Alles in Ordnung').waitFor();

      // The mark in the menu travels to the new page.
      await reset();
      await open('Veranstaltungen');
      await moved('script::before', 'menu mark travels');
      // While it travels it lies behind the labels, also the one it leaves.
      if (!calm) {
        const readable = await page.evaluate(() => {
          const mark = window.__mark;
          mark.pause();
          mark.currentTime = 0;
          const left = [...mark.effect.target.closest('.menu').querySelectorAll('a')].find((a) => a.textContent.trim() === 'Übersicht');
          const box = left.getBoundingClientRect();
          const hit = document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2);
          mark.play();
          return left.contains(hit);
        });
        assert.ok(readable, `${label}: the travelling mark covers no label`);
      }
      await frames('menu');

      // The printer appears only when loading takes longer than half a second.
      release = await hold('**/api/users*');
      await reset();
      await open('Personen').catch(() => {});
      await page.waitForTimeout(250);
      assert.equal(await page.locator('[data-printer]').count(), 0, `${label}: no printer before half a second`);
      const first = page.locator('[data-slot="skeleton"]').first();
      const before = (await first.boundingBox()).y;
      await page.locator('[data-printer]').waitFor();
      assert.equal((await first.boundingBox()).y, before, `${label}: the printer moves nothing`);
      await moved('print', 'printer pushes line by line');
      await frames('printer');
      await release();
      await page.getByRole('button', { name: 'Person einladen' }).waitFor();

      // The window grows out of its button and goes back into it.
      await reset();
      await page.getByRole('button', { name: 'Person einladen' }).click();
      await frames('window');
      await moved('window-open', 'window grows from the button');
      await reset();
      await page.getByRole('button', { name: 'Abbrechen' }).click();
      await moved('window-close', 'window shrinks back');
      await page.getByRole('dialog').waitFor({ state: 'detached' });

      // The one on/off setting is a switch.
      // Not the own entry: nobody can block themselves.
      await page.getByRole('button', { name: 'Bearbeiten' }).last().click();
      const toggle = page.getByRole('switch', { name: /Gesperrt/ });
      await toggle.click();
      assert.equal(await toggle.getAttribute('aria-checked'), 'true', `${label}: switch turns on`);
      const thumb = await toggle.locator('span').evaluate((e) => getComputedStyle(e).transitionDuration);
      assert.equal(thumb !== '0s', !calm, `${label}: switch thumb transition ${thumb}`);
      await frames('switch');
      await toggle.click();
      await page.getByRole('button', { name: 'Abbrechen' }).click();
      await page.getByRole('dialog').waitFor({ state: 'detached' });

      // The sign for light and dark turns in; a message slides up.
      await open('Mein Konto');
      await reset();
      const rows = await page.getByRole('button', { name: /^(Wie das Gerät|Hell|Dunkel)$/ }).evaluateAll((all) => new Set(all.map((b) => b.offsetTop)).size);
      assert.equal(rows, 1, `${label}: the three looks sit in one row`);
      await page.getByRole('button', { name: 'Dunkel' }).click();
      await moved('script', 'sign for light and dark turns in');
      await frames('theme');
      await page.getByRole('button', { name: 'Wie das Gerät' }).click();
      await reset();
      await page.getByRole('button', { name: 'Namen speichern' }).click();
      await page.getByText('Gespeichert.').waitFor();
      await moved('slip', 'message slides up');
      await page.locator('button[data-answer="Gespeichert"]').waitFor();
      await frames('message');

      // The list to choose from rolls out of its field.
      // The list only exists with more than one organizer.
      await page.route('**/api/organizers/all', (r) =>
        r.fulfill({ json: [{ id: 1, name: 'Akademie Beispielstadt' }, { id: 2, name: 'Zweiter Veranstalter' }] }),
      );
      await open('Gruppen');
      await page.getByRole('button', { name: 'Neue Gruppe' }).click();
      const list = page.getByRole('dialog').locator('select');
      const rolls = await list.evaluate((e) => [getComputedStyle(e).appearance, getComputedStyle(e, '::picker(select)').transitionDuration]);
      assert.equal(rolls[0], 'base-select', `${label}: styled list`);
      assert.equal(rolls[1] !== '0s', !calm, `${label}: list rolls out ${rolls[1]}`);
      await list.click();
      await frames('list');
      await page.keyboard.press('Escape');
      await page.waitForTimeout(400);
      assert.equal(await page.getByRole('dialog').count(), 1, `${label}: Escape closes the list, not the window`);
      await page.getByRole('button', { name: 'Abbrechen' }).click();

      await page.unrouteAll({ behavior: 'wait' });

      // A card is laid down when the event changes; the address field draws its tick or pushes back.
      await reset();
      await page.goto(`${shop}/#/`);
      await page.getByRole('link', { name: /Fachtag Herbst 2027/ }).click();
      await page.getByRole('heading', { level: 1, name: 'Fachtag Herbst 2027' }).waitFor();
      await moved('lay', 'card is laid down');
      await frames('card');
      await page.getByRole('button', { name: / mehr$/ }).first().click();
      await page.getByRole('button', { name: 'Weiter' }).click();
      const mail = page.getByLabel('E-Mail', { exact: true });
      await mail.fill('kim@example');
      await reset();
      await page.getByRole('button', { name: /bestellen|anmelden/i }).click();
      await moved('shove', 'field pushes back');
      // And again on every check, not only the first time.
      await page.waitForTimeout(400);
      await reset();
      await page.getByRole('button', { name: /bestellen|anmelden/i }).click();
      await moved('shove', 'field pushes back again');
      await mail.fill('kim@example.test');
      await page.locator('.field-check[data-good]').waitFor();
      await frames('field');
      await context.close();
    }
  }
}

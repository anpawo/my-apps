// The page in headless WebKit on invented payments: `node tests/ui.mjs [out.png] [folder]` (the real files of a folder are only drawn).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { webkit } from '/Users/mr/node_modules/playwright/index.mjs';
import { payments, settings } from './sample.mjs';

const ui = fileURLToPath(new URL('../ui', import.meta.url));
const [out, real] = process.argv.slice(2);
const SETTLE_MS = 500;
const TYPES = { html: 'text/html', css: 'text/css', js: 'text/javascript', woff2: 'font/woff2' };
const data = real ? { payments: readFileSync(join(real, 'payments.csv'), 'utf8'), settings: JSON.parse(readFileSync(join(real, 'tally.json'), 'utf8')) } : { payments, settings };
const browser = await webkit.launch();
const page = await browser.newPage({ viewport: { width: 1180, height: 760 }, deviceScaleFactor: 2 });
const errors = [];
page.on('pageerror', e => errors.push(e.message));
await page.clock.setFixedTime(new Date('2027-01-02T09:00:00'));
await page.addInitScript(data => {
  window.saved = [];
  window.__TAURI__ = { core: { invoke: async (command, args) => {
    if (command === 'read_tally') return structuredClone({ ...data, read: Date.now() });
    if (command === 'save_settings') return void window.saved.push(args.settings);
    throw new Error(`unknown command ${command}`);
  } } };
}, data);
await page.route('http://tally.test/**', r => {
  const file = new URL(r.request().url()).pathname.slice(1);
  r.fulfill({ body: readFileSync(join(ui, file)), contentType: TYPES[file.split('.').pop()] });
});
await page.goto('http://tally.test/index.html');
await page.waitForSelector('.month');
const month = () => page.locator('#month').textContent();
const column = n => page.locator('.column').nth(n);
assert.equal(await month(), 'December 2026', 'opens on the last month with a payment');
await page.locator('.head').first().click();
await page.waitForTimeout(SETTLE_MS);
if (out) await page.screenshot({ path: out });
await page.keyboard.press('ArrowRight');
await page.waitForTimeout(SETTLE_MS);
assert.equal(await page.locator('.month').count(), 1, 'the month that left is gone');
assert.equal(await month(), 'January 2027');
if (out) await page.screenshot({ path: out.replace('.png', '-next.png') });
if (!real) {
  assert.match(await column(0).textContent(), /Not paid yet/);
  assert.match(await column(1).textContent(), /Still to come, 557.99 €/);
  await page.keyboard.press('ArrowLeft');
  await page.waitForTimeout(SETTLE_MS);
  const gym = column(1).locator('.line', { hasText: 'City Gym' });
  await gym.hover();
  await gym.getByRole('button').click();
  assert.equal(await column(1).locator('.line', { hasText: 'City Gym' }).count(), 0, 'it left Monthly');
  assert.match(await column(2).textContent(), /City Gym/);
  assert.deepEqual(await page.evaluate(() => window.saved.at(-1).once), ['City Gym']);
}
assert.deepEqual(errors, []);
await browser.close();
console.log('ok page');

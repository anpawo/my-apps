// The last run's list shows at launch while Beeper is still answering, sends nothing, then gives way to the live one.
import assert from 'node:assert/strict';
import { readFileSync, existsSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { webkit } from '/Users/mr/node_modules/playwright/index.mjs';
import { stub } from './stub.mjs';

const ui = join(dirname(fileURLToPath(import.meta.url)), '../ui');
const TYPES = { html: 'text/html', css: 'text/css', js: 'text/javascript' };
const browser = await webkit.launch({ headless: true });
try {
  const page = await browser.newPage({ reducedMotion: 'reduce' });
  await page.addInitScript(stub);
  await page.addInitScript(() => {
    const AN_ANSWER = '2026-01-02T10:00:00.000Z';
    window.setInterval = () => 0;
    window.__reads = 0;
    localStorage.seen = JSON.stringify({ saved: AN_ANSWER });
    window.__lastPeople = { groups: [], people: [{ id: 'saved', name: 'Saved Person', imgs: [], unread: 1, last: AN_ANSWER,
      chats: [{ id: 'saved', network: 'WhatsApp', accountID: 'wa', title: 'Saved Person', unread: 1, last: AN_ANSWER, preview: { isSender: false } }] }] };
    const invoke = window.__TAURI__.core.invoke, gate = new Promise(r => { window.__answer = r; });
    window.__TAURI__.core.invoke = async (cmd, args) => {
      if (cmd === 'api' && /\/saved\/read$/.test(args.path)) window.__reads++;
      if (cmd === 'people') await gate;
      return invoke(cmd, args);
    };
  });
  await page.route('https://one-text.test/**', route => {
    const file = new URL(route.request().url()).pathname.slice(1) || 'index.html', path = join(ui, file);
    return route.fulfill(existsSync(path) ? { body: readFileSync(path), contentType: TYPES[file.split('.').pop()] } : { status: 404, body: '' });
  });
  await page.goto('https://one-text.test/');
  const timeout = 3000;
  await page.waitForFunction(() => document.querySelector('#list').textContent.includes('Saved Person'), null, { timeout });
  assert.equal(await page.evaluate(() => state.byId.get('saved').unread), 0);
  assert.equal(await page.evaluate(() => __reads), 0);
  console.log('PASS: the saved list shows before Beeper answers and sends no read receipt');
  await page.evaluate(() => __answer());
  await page.waitForFunction(() => state.byId.size > 1 && !state.byId.has('saved'), null, { timeout });
  console.log('PASS: the live list replaces the saved one');
} finally {
  await browser.close();
}

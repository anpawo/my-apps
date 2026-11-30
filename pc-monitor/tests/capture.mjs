// Draws the page from a saved reading (read_pc's JSON) in headless WebKit: `node tests/capture.mjs <reading.json> <out.png>`.
import { webkit } from '/Users/mr/node_modules/playwright/index.mjs';
import { readFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const [readingPath, outPath = '/tmp/pc-monitor.png'] = process.argv.slice(2);
const reading = JSON.parse(readFileSync(readingPath, 'utf8'));
const ui = join(dirname(fileURLToPath(import.meta.url)), '../ui');
// Long enough for the cards' count-up (1 s) and the rows' fade to end.
const SETTLE_MS = 1500;

const browser = await webkit.launch();
const page = await browser.newPage({ viewport: { width: Number(process.env.W ?? 1080), height: Number(process.env.H ?? 780) }, deviceScaleFactor: 2 });
await page.addInitScript(r => { window.__TAURI__ = { core: { invoke: async () => structuredClone(r) } }; }, reading);
await page.route('http://pcmon.test/**', r => {
  const file = new URL(r.request().url()).pathname.slice(1) || 'index.html';
  r.fulfill({ body: readFileSync(join(ui, file)), contentType: { html: 'text/html', css: 'text/css', js: 'text/javascript' }[file.split('.').pop()] });
});
await page.goto('http://pcmon.test/index.html');
await page.waitForTimeout(SETTLE_MS);
await page.screenshot({ path: outPath });
await browser.close();
console.log(outPath);

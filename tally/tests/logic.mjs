// The sorting alone: `node tests/logic.mjs`.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { payments, settings } from './sample.mjs';
const { parseCsv, months, moved } = new Function(`${readFileSync(new URL('../ui/logic.js', import.meta.url), 'utf8')}; return { parseCsv, months, moved };`)();

const rows = parseCsv(payments);
const at = (month, today = '2026-12-31') => months(rows, settings, today).find(m => m.month === month);
const names = list => list.map(x => x.name);
const tests = {
  'files a payment made once a month for the same amount under monthly'() {
    assert.deepEqual(names(at('2026-12').regular), ['Loan', 'Codehelper', 'City Gym', 'Musicbox']);
  },
  'splits the pay and files it under the month it names'() {
    assert.deepEqual(at('2026-12').salary.parts.map(p => p.amount), [1560, 400, 90]);
    assert.equal(at('2026-11').salary.total, 1400);
    assert.equal(at('2026-11').salary.estimated, true);
  },
  'counts neither savings nor investments as spent'() {
    const { total } = at('2026-12');
    assert.deepEqual([total.in, total.monthly, total.once, total.left, total.invested], [2100, -557.99, -195.84, 1346.17, 300]);
  },
  'lists what is still to come in the current month only'() {
    assert.deepEqual(names(at('2027-01', '2027-01-02').expected), ['Loan', 'Codehelper', 'City Gym', 'Musicbox']);
    assert.deepEqual(at('2026-12', '2027-01-02').expected, []);
  },
  'moves a shop to the other column and back'() {
    const find = s => months(rows, s, '2026-12-31').flatMap(m => [...m.regular, ...m.groups]).flatMap(x => x.list).find(p => p.name === 'Musicbox');
    const once = moved(settings, find(settings));
    assert.equal(find(once).monthly, false);
    assert.equal(find(moved(once, find(once))).monthly, true);
  },
  'reads the shop in the wording when the bank gives no merchant'() {
    assert.ok(names(rows).includes('Pixel*Games'));
  },
};
for (const [name, run] of Object.entries(tests)) { run(); console.log(`ok ${name}`); }

// Headless WebKit (the engine Tauri uses on macOS) on a made-up reading of the PC: `node tests/ui.mjs [out dir]`.
// Checks the fit logic, then draws the page and saves out/page.png (and out/down.png, the PC not answering).
import { webkit } from '/Users/mr/node_modules/playwright/index.mjs';
import { readFileSync, mkdirSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath } from 'node:url';

const ui = join(dirname(fileURLToPath(import.meta.url)), '../ui');
const out = process.argv[2] || '/tmp/pc-monitor-ui';
mkdirSync(out, { recursive: true });
const fails = [];
const check = (ok, what) => { console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}`); if (!ok) fails.push(what); };

const G = 1073741824, now = Math.floor(Date.now() / 1000);
// Shaped like the PC on 30/11 00:40: two model servers asleep, a job downloading before its benchmark, a second job
// queued behind it, a loose download and a loose search.
const pc = {
  now, host: 'mr-pc', boot: now - 9000, load: [0.42, 0.3, 0.2], cpus: 16,
  memory: { total: 32 * G, available: 26 * G, swap_total: 16 * G, swap_used: 2 * G },
  disks: [{ mount: '/', total: 128 * G, free: 20 * G }],
  services: [
    { unit: 'llama-cpp', description: '', active: 'active', sub: 'running', since: now - 5000, restarts: 0, rss: 262e6, gpu: 113e6,
      models: [{ name: 'Qwen3.6-35B-A3B-Q4_K_M.gguf', size: 22 * G }], ports: [8080], alias: 'qwen3.6-35b-a3b', pid: 1, speed: { decode: 28.93, prefill: 540, at: now - 60 } },
    { unit: 'llama-gemma4', description: '', active: 'active', sub: 'running', since: now - 2000, restarts: 20, rss: 750e6, gpu: 104e6,
      models: [{ name: 'gemma-4-26B-A4B-it-Q4_K_M.gguf', size: 16 * G }, { name: 'gemma-4-assistant.Q8_0.gguf', size: G / 2 }], ports: [8090], alias: 'gemma', pid: 2 },
    { unit: 'ollama', description: '', active: 'active', sub: 'running', since: now - 9000, restarts: 0, rss: 100, gpu: 0, models: [], ports: [], alias: null, pid: 3 }],
  jobs: [
    { unit: 'heretic', description: '[systemd-run] /srv/bench/heretic.sh', script: '/srv/bench/heretic.sh', since: now - 6600, pid: 10, rss: 27e6, gpu: 0,
      waits: [], stops: ['llama-cpp', 'llama-gemma4'], models: [{ name: 'gemma-assistant.Q8_0.gguf', size: G / 2 }, { name: 'heretic.gguf', size: 16 * G, partial: true }],
      ports: [8091], phase: { kind: 'download', what: 'heretic.gguf.part' }, log: { path: '/srv/bench/heretic.log', lines: ['00:12 downloading heretic.gguf'], mtime: now - 60 }, processes: 2, shareable: true },
    { unit: 'np2', description: '[systemd-run] /srv/bench/np2.sh', script: '/srv/bench/np2.sh', since: now - 3000, pid: 11, rss: 8e6, gpu: 0,
      waits: ['heretic'], stops: ['llama-cpp', 'llama-gemma4'], models: [{ name: 'Qwen.gguf', size: 22 * G }, { name: 'gemma.gguf', size: 16 * G }, { name: 'gemma-assistant.Q8_0.gguf', size: G / 2 }],
      ports: [8091], phase: null, log: null, processes: 2 }],
  loose: [
    { pid: 20, since: now - 4000, args: 'bash -c aria2c', rss: 21e6, gpu: 0, phase: { kind: 'download', what: 'big.gguf.part' }, models: [{ name: 'big.gguf', size: 20 * G }], ports: [], log: null },
    { pid: 21, since: now - 1500, args: 'bash -c atsa', rss: 286e6, gpu: 0, phase: { kind: 'process', what: '/home/u/atsa/venv/bin/python3 /home/u/atsa/venv/bin/atsa run --symbols X' },
      models: [], ports: [], log: { path: '/x/run2.log', lines: ['gen 1'], mtime: now - 100 } }],
  ssh: [], downloads: [{ name: 'big.gguf', mtime: now - 30, total: 20 * G, done: 9 * G }, { name: 'heretic.gguf', mtime: now - 20, total: 16 * G, done: 15.98 * G }],
  models: [], clients: [{ port: 8080, peer: '100.64.0.2' }], ollama: [], rotation: { task: '02-net', tasks: 3, used: 300, hold: false, working: true, since: now - 600, rss: 255e6, deadline: now + 41 * 60 + 30,
    waits: null, worker_model: 'qwen3.6-35b-a3b', sessions: 2, next_review: now + 900,
    list: [{ name: '01-features', title: 'Features', about: 'Finds features.', runner: 'agent', models: [], review_minutes: 60 },
      { name: '02-net', title: 'Net money', about: 'Scores rules on money.', runner: 'agent', models: [], review_minutes: 30 },
      { name: '03-noise', title: 'Noise', about: 'Noise-area variants.', runner: 'script', models: ['gemma-4-26b-a4b'], review_minutes: 60, minutes: 90 }],
    hours: [{ kind: 'hour', id: 'hour-01-features-1', task: '01-features', title: 'Features', start: now - 4200, end: now - 1200, result: 'done', verdict: 'no progress.' },
      { kind: 'hour', id: 'hour-01-old-name-1', task: '01-features', was: '01-old-name', title: '01-old-name', start: now - 90000, end: now - 86400, result: 'done', verdict: 'first steps.' },
      { kind: 'hour', id: 'hour-03-noise-1', task: '03-noise', title: 'Noise', start: now - 8000, end: now - 7000, result: 'yielded', why: 'job unit heretic', verdict: null }] },
  kept: '/mnt/d/pc-history',
  history: [{ kind: 'job', id: 'job-mtp-np2-1', unit: 'mtp-np2', description: '/srv/bench/mtp-np2.sh', start: now - 1800, end: now - 1560, result: 'ok', log: 'done: 41.2 tok/s', count: 1, failed: 0 },
    { kind: 'job', id: 'job-massive-backfill-9-9', unit: 'massive-backfill', description: 'Massive backfill: SPY 1-minute bars', start: now - 20000, end: now - 3000, result: 'ok', log: null, count: 25, failed: 0 },
    { kind: 'job', id: 'job-gemma4-heretic-1', unit: 'gemma4-heretic', description: '/srv/bench/gemma4-heretic.sh', start: now - 9000, end: now - 1700, result: 'exit-code', log: '00:41 download failed', count: 1, failed: 1 },
    { kind: 'job', id: 'job-run-p2596570-i6790487-1', unit: 'run-p2596570-i6790487', description: '/run/wfv-low.sh', start: now - 900, end: now - 899, result: 'exit-code', log: null, count: 1, failed: 1 },
    { kind: 'job', id: 'job-nixos-rebuild-switch-to-configuration-1', unit: 'nixos-rebuild-switch-to-configuration', description: 'switch', start: now - 800, end: now - 798, result: 'ok', log: null, count: 1, failed: 0 }],
  gpu: { name: 'RTX', total: 6 * G, used: 236e6, util: 0, procs: [{ pid: 1, bytes: 113e6 }] },
};
const browser = await webkit.launch();
const page = await browser.newPage({ viewport: { width: 1080, height: 780 }, deviceScaleFactor: 2 });
const errors = [];
page.on('pageerror', e => errors.push(e.message));
page.on('console', m => m.type() === 'error' && errors.push(m.text()));
await page.addInitScript(({ pc }) => {
  window.__reply = { host: 'mr-pc', pc, ideas: '# Ideas\n\nformat line\n- 30/11 Qwen heretic on the test: compare with 64/74\n- try ngram drafts\n' };
  window.__reorders = [], window.__passiveOrders = [], window.__moves = [], window.__details = [], window.__minutes = [];
  window.__TAURI__ = { core: { invoke: async (cmd, args) => {
    if (cmd === 'reorder_queue') {
      // the PC's reorder: the waiting jobs take the places sent
      window.__reorders.push(args.names);
      for (const j of window.__reply.pc.jobs) if (j.place) {
        j.place = args.names.indexOf(j.unit) + 1;
        j.after = args.names[j.place - 2] ?? 'heretic';
      }
      return { ok: true, order: args.names };
    }
    if (cmd === 'reorder_passive') {
      // next-order: the tasks after the current one in the order sent
      window.__passiveOrders.push(args.names);
      const r = window.__reply.pc.rotation, cur = r.list.find(t => t.name === r.task);
      r.list = [cur, ...args.names.map(n => r.list.find(t => t.name === n))];
      return { ok: true, order: args.names };
    }
    // /srv/queue/move: the rows sent take their places in the other list, or leave
    const pc = window.__reply.pc, r = pc?.rotation, place = names => pc.jobs.forEach(j => { if (names.includes(j.unit)) j.place = names.indexOf(j.unit) + 1; });
    if (cmd === 'move_to_priority') {
      window.__moves.push([cmd, args]);
      const t = r.list.find(x => x.name === args.name);
      pc.jobs.push({ unit: 'idle-task-' + t.name, task: t.name, description: t.title, title: t.title, about: t.about, script: '/srv/idle/task-job.sh', since: pc.now, pid: 40, rss: 4e6, gpu: 0,
        waits: ['heretic'], stops: [], models: [], ports: [], phase: null, log: null, processes: 2 });
      r.list = r.list.filter(x => x !== t);
      place(args.names);
      return { ok: true, order: args.names };
    }
    if (cmd === 'move_to_passive') {
      window.__moves.push([cmd, args]);
      const j = pc.jobs.find(x => x.unit === args.unit);
      j.passive = true; delete j.place;
      place(pc.jobs.filter(x => x.place).sort((a, b) => a.place - b.place).map(x => x.unit));
      const row = { name: 'job:' + j.unit, job: j.unit, title: j.title ?? j.unit, about: j.about ?? '', runner: 'job', models: [], review_minutes: null };
      r.list = [r.list[0], ...args.names.map(n => n === row.name ? row : r.list.find(x => x.name === n))];
      return { ok: true, order: args.names };
    }
    if (cmd === 'remove_row') {
      window.__moves.push([cmd, args]);
      if (args.name.startsWith('job:')) pc.jobs = pc.jobs.filter(x => x.unit !== args.name.slice(4));
      r.list = r.list.filter(x => x.name !== args.name);
      place(pc.jobs.filter(x => x.place).sort((a, b) => a.place - b.place).map(x => x.unit));
      return { ok: true, order: [] };
    }
    if (cmd === 'set_minutes') {
      window.__minutes.push(args);
      const pc = window.__reply.pc, t = pc.rotation.list.find(x => x.name === args.name), j = pc.jobs.find(x => x.unit === args.name);
      if (args.kind === 'task' && t) t.minutes = args.minutes || 60;
      if (args.kind === 'job' && j) j.minutes = args.minutes || null;
      return { ok: true, order: [] };
    }
    if (cmd === 'history_detail') {
      window.__details.push(args.id);
      return { ok: true, text: `# Review\n\n**Verdict: no progress.**\n\ndetails of ${args.id}` };
    }
    if (cmd !== 'read_pc') throw new Error(`unknown command ${cmd}`);
    return structuredClone(window.__reply);
  } } };
}, { pc });
await page.route('http://pcmon.test/**', r => {
  const file = new URL(r.request().url()).pathname.slice(1) || 'index.html';
  const type = { html: 'text/html', css: 'text/css', js: 'text/javascript' }[file.split('.').pop()];
  r.fulfill({ body: readFileSync(join(ui, file)), contentType: type });
});
await page.goto('http://pcmon.test/index.html');
await page.waitForSelector('#queue .row');

const logic = await page.evaluate(() => {
  const s = window.__reply.pc, list = consumers(s), by = Object.fromEntries(list.map(c => [c.id, c])), cap = capacity(s);
  const starting = structuredClone(s); starting.services[0].active = 'activating';
  const clash = { id: 'x', kind: 'job', state: 'working', now: 0, need: GiB, ports: [8091], waits: [], stops: [], usesModel: true };
  const held = 16 * GiB + GiB / 2 + 21e6 + 286e6;
  return {
    queued: by.np2?.state, heretic: by.heretic?.state, hereticNeed: by.heretic?.need / GiB, np2Need: by.np2?.need / GiB,
    looseDownload: by['download big.gguf']?.usesModel, atsa: !!by['atsa run'], qwen: by['llama-cpp']?.state, gemmaNeed: by['llama-gemma4']?.need / GiB,
    starting: consumers(starting).some(c => c.id === 'llama-cpp'), ollama: !!by.ollama, cap: cap / GiB,
    both: verdict(by['llama-cpp'], by['llama-gemma4'], cap).kind, seq: verdict(by.np2, by.heretic, cap).kind,
    excl: verdict(by.heretic, by['llama-cpp'], cap).kind, fits: verdict(by['atsa run'], by['llama-cpp'], cap).kind,
    clash: verdict(clash, by.heretic, cap).kind,
    noPair: !pairs(list, cap).some(p => p.a === 'download big.gguf' && p.b === 'atsa run'),
    working: working(list).map(c => c.id).join(','), room: room(s, list) === cap - SYSTEM_RESERVE - held,
    roomNp2: roomFor(s, list, by.np2) / GiB, steps: ['run-p2596570-i6790487', 'nixos-rebuild-switch-to-configuration', 'gemma4-sweep'].map(systemStep).join(),
    forever: commandName('/usr/bin/python3 -u /a/b/forever.py --x'), hours: duration(3 * 3600 + 5 * 60), days: duration(90000),
    rate: rate({ done: 100, total: 1000 }, 0, { done: 300, total: 1000 }, 10), mb: gb(300 * 1048576),
  };
});
check(logic.queued === 'queued' && logic.heretic === 'working', 'a job waiting on an active job and doing nothing is queued, a downloading one works');
check(logic.hereticNeed === 16.5 && logic.np2Need === 22.5, 'a job peaks at its largest model plus its drafter, not their sum');
check(logic.looseDownload === false && logic.atsa, 'a loose download holds no model; a loose python job is named after its program and verb');
check(logic.qwen === 'sleeping' && logic.gemmaNeed === 16.5, 'a server under 2 GB is asleep and still needs its model and drafter');
check(logic.starting && !logic.ollama, 'a server still starting counts toward the fit; ollama with nothing loaded does not');
check(logic.cap === 38 && logic.both === 'tooBig', 'capacity is RAM plus VRAM, and both servers awake exceed it');
check(logic.seq === 'sequential' && logic.excl === 'exclusive' && logic.fits === 'fits' && logic.clash === 'portClash', 'waiting, stopping, fitting and port clash verdicts');
check(logic.noPair && logic.working === 'heretic,download big.gguf,atsa run', 'no pair between two jobs without a model; working lists the busy jobs');
check(logic.room, 'room leaves out servers a working job stops');
check(Math.abs(logic.roomNp2 - (36 - (21e6 + 286e6) / G)) < 1e-9, `a queued job gets back what it waits for and the servers it stops (${logic.roomNp2})`);
check(logic.steps === 'true,true,false', 'NixOS rebuilds and agents\' one-off units are system steps, a named job is not');
check(logic.forever === 'forever.py' && logic.hours === '3 h 05 min' && logic.days === '1 d 1 h' && logic.mb === '300 MB', 'names and durations');
check(logic.rate?.perSecond === 20 && logic.rate?.left === 35, 'rate and time left from two readings');

// The page drawn from that reading: the queue in the side bar, the gauges across, then Models and History.
await page.waitForTimeout(1200);
const seen = await page.evaluate(() => ({
  running: [...document.querySelectorAll('#running .row')].map(r => r.dataset.key), queue: [...document.querySelectorAll('#queue .row')].map(r => r.dataset.key),
  passive: [...document.querySelectorAll('#passive .row')].map(r => `${r.dataset.key}:${r.querySelector('.name').textContent}:${r.querySelector('.len')?.textContent}${r.querySelector('.fig > :not(.len), .sub') ? '+more' : ''}`),
  chosen: document.querySelector('.blocks .row.on')?.dataset.key,
  head: document.querySelector('#page .detail h3')?.textContent,
  column: [...document.querySelectorAll('#page > .panel h3')].map(h => h.textContent), tabs: document.querySelectorAll('#tabs, .tab').length,
  warns: [...document.querySelectorAll('#alerts [role=alert]')].map(e => e.textContent),
  pill: document.querySelector('#status').textContent,
  gauges: document.querySelectorAll('#gauges .gauge').length,
  overflow: document.documentElement.scrollWidth > innerWidth,
}));
const gear = await page.evaluate(() => {
  const p = document.querySelector('.side-panel').getBoundingClientRect(), g = document.querySelector('#gear .ico').getBoundingClientRect();
  return { top: g.top - p.top, right: p.right - g.right };
});
const themes = await page.evaluate(() => [
  ['Robustness critic', 'Challenge every rule result in work/fischer-copy/findings.md'], ['Crypto strategies: local evolve, forward tests', 'Backtest BTC rules'],
  ['10-opti-apps', "Evolve his apps' hot functions"], ['07-opti-backtests', 'Speed up the backtests'], ['Better local models for this PC', ''], ['gemma4-sweep', '/srv/bench/gemma4-sweep.sh'], ['nixos-rebuild', ''],
].map(t => theme(...t).word).join() + '|' + [...document.querySelectorAll('#running [data-key^="task "] .theme, #passive .row .theme')].length);
check(themes === 'Trading,Crypto,Opti,Opti,Models,Models,Other|3', `each item's pill names its kind of work, opti tasks first, crypto before trading, and every passive row has one (${themes})`);
const ring = await page.evaluate(() => {
  const n = document.querySelector('#running [data-key="task 02-net"] .name').getBoundingClientRect(), d = document.querySelector('#running [data-key="task 02-net"] .dot').getBoundingClientRect();
  return Math.min(d.left - n.left, d.top - n.top, n.bottom - d.bottom);
});
check(ring >= 4, `the running dot's 4 px pulse ring fits inside its name's clip (${ring.toFixed(1)} px)`);
check(Math.abs(gear.top - gear.right) < 1, `the gear stands as far from the panel's right edge as from its top (${JSON.stringify(gear)})`);
check(seen.running.join() === 'job heretic,loose 20,loose 21,task 02-net' && seen.queue.join() === 'job np2',
  `Running: the job, both loose processes and the passive task at work; Priority: the queued job; downloads a step shows are not repeated (${seen.running} / ${seen.queue})`);
check(seen.passive.join() === 'task 03-noise:Noise:90 min,task 01-features:Features:60 min', `Passive: the tasks waiting their hour, in turn, each its name and its length alone (${seen.passive})`);
const idle = await page.evaluate(() => runningItems({ jobs: [], loose: [], ssh: [], services: [], clients: [], downloads: [], rotation: null, now: 0 }, []).map(x => `${x.key}:${x.name}`).join());
check(idle === 'idle:Nothing runs', `Running is never empty: with nothing at work it says the PC is idle (${idle})`);
check(!seen.chosen && !seen.head && seen.column.join() === 'Models,History' && !seen.tabs, `with nothing chosen, the column under the gauges: Models, then History, no tabs (${seen.chosen} / ${seen.column} / ${seen.tabs})`);
check(seen.warns.join() === 'Jobs run outside the one queue', `an alert over the queue when more than one job works (${seen.warns})`);
check(/^mr-pc up 2 h 30 min · load 0.42 on 16 CPUs/.test(seen.pill), `the status line says the PC is up, how long and its load (${seen.pill})`);
check(seen.gauges === 5 && !seen.overflow, `five gauges, nothing wider than the window (${seen.gauges})`);
const board = await page.evaluate(() => {
  const box = el => el.getBoundingClientRect(), g = box(document.querySelector('#gauges'));
  const cols = [...document.querySelectorAll('#page > .panel')];
  return { order: cols.every(c => g.bottom < box(c).top) && box(cols[0]).right < box(cols[1]).left,
    scrollers: cols.map(c => `${getComputedStyle(c).overflowY}/${c.offsetWidth - c.clientWidth - 2}`).join(), lifted: cols.every(c => getComputedStyle(c).boxShadow !== 'none') };
});
check(board.order && board.lifted && board.scrollers === 'auto/0,auto/0',
  `the gauges across the top, Models and History lifted columns side by side under them, each scrolling on its own with no scrollbar drawn (${JSON.stringify(board)})`);
await page.screenshot({ path: join(out, 'page.png') });

// The passive task at work clicked: what it is, its hour, and why its model, figures in bold.
await page.click('#running .row[data-key="task 02-net"]');
await page.waitForTimeout(400);
const task = await page.evaluate(() => ({
  head: document.querySelector('#page .detail h3')?.textContent, pill: document.querySelector('#page .detail .pill')?.textContent,
  facts: [...document.querySelectorAll('#page .detail > .part:nth-child(2) .facts dt')].map(d => d.textContent),
  model: document.querySelector('#page .model .top b')?.textContent,
  why: document.querySelectorAll('#page .why-list li').length,
  speed: [...document.querySelectorAll('#page .model dd')].map(d => d.textContent).find(t => /tok\/s/.test(t)),
  plainName: !document.querySelector('#page .model dd b')?.textContent.includes('3.6'),
}));
check(task.head === 'Net money' && task.pill === 'Runs' && task.model === 'qwen3.6-35b-a3b' && task.why === 3,
  `the passive task's page names its model and three reasons (${JSON.stringify(task)})`);
check(task.facts.join() === 'Runs as,This hour,Sessions,Review,Holds' && /^28\.9 tok\/s decode/.test(task.speed ?? '') && task.plainName,
  `its figures: the hour, sessions, review, what it holds, and the server's last speed (${task.facts} / ${task.speed})`);
await page.screenshot({ path: join(out, 'task.png') });

// A job's page says its queue tag: shareable when turn --shareable marked it, monolith otherwise.
const tagOf = async key => {
  await page.click(`.blocks [data-key="${key}"] .name`);
  await page.waitForTimeout(300);
  return page.evaluate(() => [...document.querySelectorAll('#page .facts dt')].find(d => d.textContent === 'Tag')?.nextElementSibling?.textContent);
};
const tags = [await tagOf('job heretic'), await tagOf('job np2')];
check(/^shareable/.test(tags[0] ?? '') && /^monolith/.test(tags[1] ?? ''), `shows a shareable job and a monolith with their tags (${tags})`);
const rowTags = await page.evaluate(() => [...document.querySelectorAll('#running [data-key^="job "], #queue [data-key^="job "], #passive [data-key^="task "]')]
  .map(r => `${r.dataset.key}:${r.classList.contains('shared') ? 'shared' : 'alone'}:${r.querySelectorAll('.pill').length}:${getComputedStyle(r).borderTopColor}`));
const edge = t => t.split(':').pop();
check(rowTags.filter(t => t.includes(':shared:')).map(t => t.split(':')[0]).join() === 'job heretic' && rowTags.every(t => !/:[2-9]:/.test(t))
  && edge(rowTags.find(t => t.startsWith('job heretic'))) !== edge(rowTags.find(t => t.startsWith('task '))),
  `no Monolith pill, only the shareable job has its own border color (${rowTags})`);

// Back to the column (the chosen row clicked again), then the history: each row opens its page with the details
// kept on the PC.
await page.click('#queue [data-key="job np2"]');
await page.waitForTimeout(300);
const tests = await page.evaluate(() => ({
  pills: [...document.querySelectorAll('#s-history .item .pill')].map(p => p.textContent), more: document.querySelector('#s-history .empty.small')?.textContent,
  text: document.querySelector('#s-history')?.textContent, note: document.querySelector('#s-history .note')?.textContent,
}));
check(tests.pills.join() === 'Done,Gave way,Done,Done,Failed,Done', `the passive hours, then the jobs, each newest first (${tests.pills})`);
check(/25 runs/.test(tests.text) && /Massive backfill: SPY/.test(tests.text), `a job run again and again is one row with its count and description (${tests.text})`);
check(/review: no progress\./.test(tests.text) && /kept in \/mnt\/d\/pc-history/.test(tests.note ?? ''), `a passive hour shows its review's verdict, the note where all is kept (${tests.note})`);
check(/2 system steps/.test(tests.more ?? ''), `system steps are counted, not listed (${tests.more})`);
const models = await page.evaluate(() => ({ lead: document.querySelector('#s-models .lead')?.textContent, why: [...document.querySelectorAll('#s-models .item p')].some(p => p.textContent.startsWith('why: Mixture')) }));
check(/^Room for one more model of up to/.test(models.lead ?? '') && models.why, `Models: the room left, then each server with why its model (${JSON.stringify(models)})`);
await page.click('#s-history [data-key="hist hour-01-features-1"]');
await page.waitForTimeout(400);
const hist = await page.evaluate(() => ({
  head: document.querySelector('#page .detail h3')?.textContent, about: document.querySelector('#page .detail .about')?.textContent,
  log: document.querySelector('#page .detail pre.log')?.textContent, asked: window.__details.join(), back: !document.querySelector('#back').hidden,
}));
check(hist.head === 'Features' && hist.about === 'no progress.' && /details of hour-01-features-1/.test(hist.log ?? '') && hist.asked === 'hour-01-features-1' && hist.back,
  `a history row clicked opens its page with the details read once from the PC, and Back shows (${JSON.stringify(hist)})`);
await page.screenshot({ path: join(out, 'history.png') });
await page.keyboard.press('Escape');
await page.waitForTimeout(300);
const back = await page.evaluate(() => [[...document.querySelectorAll('#page > .panel h3')].map(h => h.textContent).join(), document.querySelector('#back').hidden].join('|'));
check(back === 'Models,History|true', `Escape gives the column back (${back})`);
const blocks = await page.evaluate(() => ['#s-models', '#s-history'].map(id => [...document.querySelectorAll(`${id} .rows > .item`)]
  .every(e => getComputedStyle(e).borderLeftWidth === '1px' && parseFloat(getComputedStyle(e).borderTopLeftRadius) > 0)).join());
check(blocks === 'true,true', `each server and each run is a block of its own in its column (${blocks})`);

// A task's page ends on its own past hours; one opened goes back to the task on Escape.
await page.click('#passive .row[data-key="task 01-features"]');
await page.waitForTimeout(300);
const past = await page.evaluate(() => [...document.querySelectorAll('#page .detail .runs > [data-key]')].map(e => e.dataset.key).join());
const pastNames = await page.evaluate(() => [...document.querySelectorAll('#page .detail .runs > [data-key] b')].map(b => b.textContent).join());
check(past === 'hist hour-01-features-1,hist hour-01-old-name-1' && pastNames === 'Features,Features', `a task's page lists its own past hours, those under its old name too, with its name now (${past} / ${pastNames})`);
await page.click('#page .detail .runs > [data-key="hist hour-01-features-1"]');
await page.waitForTimeout(300);
const pastOpen = await page.evaluate(() => document.querySelector('#page .detail h3')?.textContent + '|' + document.querySelector('#page .detail .note')?.textContent);
await page.keyboard.press('Escape');
await page.waitForTimeout(300);
const backToTask = await page.evaluate(() => document.querySelector('#page .detail h3')?.textContent + '|' + document.querySelector('.blocks .row.on')?.dataset.key);
check(/^Features\|/.test(pastOpen) && !/^task/.test(pastOpen.split('|')[1]) && backToTask === 'Features|task 01-features', `the hour opens its page, Escape goes back to the task (${pastOpen} / ${backToTask})`);
await page.keyboard.press('Escape');
await page.waitForTimeout(300);
await page.click('#ideas .row[data-key="idea 0"]');
await page.waitForTimeout(400);
const ideas = await page.evaluate(() => ({
  rows: [...document.querySelectorAll('#ideas .row')].map(r => [r.querySelector('.name').textContent, r.querySelector('.sub') ? '+sub' : '', r.querySelector('.fig').textContent].join('|')),
  counts: ['running', 'queue', 'passive', 'ideas'].map(id => document.getElementById('n-' + id).textContent).join(),
  page: [document.querySelector('#page .detail h3')?.textContent, document.querySelector('#page .detail .about')?.textContent].join('|'),
}));
check(ideas.rows.join() === 'Qwen heretic on the test||30/11,try ngram drafts||', `the Ideas block: title and date from each list line, no line under the title, prose skipped (${ideas.rows})`);
check(ideas.counts === '4,1,2,2' && ideas.page === 'Qwen heretic on the test|compare with 64/74', `four blocks with their counts; an idea clicked opens its page (${ideas.counts} / ${ideas.page})`);
await page.click('#ideas .row[data-key="idea 0"]');
await page.waitForTimeout(300);
// ↓ from the column chooses the first queue item; a second reading with a loose job gone drops its row, without an error.
await page.keyboard.press('ArrowDown');
await page.evaluate(() => { window.__reply.pc.loose.pop(); window.__reply.pc.downloads[0].done += GiB; window.__reply.pc.now += 10; });
await page.keyboard.press('Meta+r');
await page.waitForTimeout(600);
const after = await page.evaluate(() => [document.querySelectorAll('#running .row').length, document.querySelector('#running .row.on')?.dataset.key]);
check(after[0] === 3 && after[1] === 'job heretic', `⌘R reads again: the gone job leaves Running, the chosen item stays (${after})`);

// Jobs waiting their turn in /srv/queue/order: a drag lifts one, the others slide out of its way, the drop sends the
// new order to the PC and the row glides into its place; a plain click still opens the job's page.
await page.evaluate(() => {
  const s = window.__reply.pc;
  ['q-one', 'q-two', 'q-three'].forEach((unit, i, all) => s.jobs.push({ unit, description: `[systemd-run] /srv/bench/${unit}.sh`, script: `/srv/bench/${unit}.sh`,
    since: s.now - 100, pid: 30 + i, rss: 4e6, gpu: 0, waits: ['heretic', ...all.slice(0, i)], stops: [], models: [], ports: [], phase: { kind: 'process', what: 'systemctl show' },
    log: null, processes: 2, place: i + 1, after: i ? all[i - 1] : 'heretic', title: unit === 'q-two' ? 'Second bench' : null, about: unit === 'q-two' ? 'Times the second bench.' : null }));
});
await page.keyboard.press('Meta+r');
await page.waitForTimeout(700);
const rank = () => page.evaluate(() => [...document.querySelectorAll('#queue .rank .place')].map(p => `${p.querySelector('.num').textContent}:${p.querySelector('.item').dataset.unit}`).join());
const ranked = await rank();
check(ranked === '1:q-one,2:q-two,3:q-three', `waiting jobs are drawn as the priority list in their queue order (${ranked})`);
const lines = await page.evaluate(() => [...document.querySelectorAll('#queue .rank .item')].map(e => `${e.querySelector('.name').textContent}${e.querySelector('.sub') ? '+sub' : ''}${[...e.querySelectorAll('.fig > :not(.len)')].map(x => x.textContent).join('')}`).join());
check(lines === 'q-one,Second bench,q-three', `each waiting job is one line named by its --description, and one loading no model always fits (${lines})`);

// Each row's length: a chip that opens the setter, which sends the minutes to the PC (/srv/queue/set-minutes).
const chips = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('.blocks .row')].filter(r => r.querySelector('.len')).map(r => [r.dataset.key, r.querySelector('.len').textContent])));
check(chips['task 02-net'] === '41 of 60 min' && chips['job heretic'] === 'until done' && chips['job q-one'] === 'until done' && chips['task 03-noise'] === '90 min',
  `each row shows how long it runs: minutes left of its length at work, its length waiting, until done for a plain job (${JSON.stringify(chips)})`);
const viewBefore = await page.evaluate(() => document.querySelector('#page').innerHTML.length);
await page.click('#passive [data-key="task 03-noise"] .len');
await page.waitForTimeout(250);
const setter = await page.evaluate(() => ({ shown: !document.querySelector('#len-set').hidden, text: document.querySelector('#len-set p').textContent,
  presets: [...document.querySelectorAll('#len-set .presets button')].map(b => b.textContent + (b.classList.contains('on') ? '*' : '')).join(), value: document.querySelector('#len-set input').value,
  focused: document.activeElement === document.querySelector('#len-set input'), page: document.querySelector('#page').innerHTML.length }));
check(setter.shown && setter.text === 'Run Noise for' && setter.presets === '30 min,1 h,2 h,4 h' && setter.value === '90' && setter.focused && setter.page === viewBefore,
  `a length chip clicked opens the setter for its row, not the row's page (${JSON.stringify(setter)})`);
await page.click('#len-set .presets button[data-m="120"]');
await page.waitForTimeout(700);
const afterSet = await page.evaluate(() => ({ sent: JSON.stringify(window.__minutes), chip: document.querySelector('#passive [data-key="task 03-noise"] .len').textContent, shown: !document.querySelector('#len-set').hidden }));
check(afterSet.sent === '[{"kind":"task","name":"03-noise","minutes":120}]' && afterSet.chip === '120 min' && !afterSet.shown,
  `a preset sets the task's minutes on the PC and the row shows the new length (${JSON.stringify(afterSet)})`);
await page.click('#queue [data-key="job q-one"] .len');
await page.waitForTimeout(250);
const jobPresets = await page.evaluate(() => [...document.querySelectorAll('#len-set .presets button')].map(b => b.textContent).join());
await page.fill('#len-set input', '45');
await page.keyboard.press('Enter');
await page.waitForTimeout(700);
const typed = await page.evaluate(() => ({ sent: JSON.stringify(window.__minutes.at(-1)), chip: document.querySelector('#queue [data-key="job q-one"] .len').textContent }));
check(jobPresets === '30 min,1 h,2 h,4 h,until done' && typed.sent === '{"kind":"job","name":"q-one","minutes":45}' && typed.chip === '45 min',
  `a job's setter offers until done, and minutes typed then Enter set its limit (${jobPresets} / ${JSON.stringify(typed)})`);
await page.click('#queue [data-key="job q-one"] .len');
await page.waitForTimeout(250);
await page.keyboard.press('Escape');
await page.waitForTimeout(250);
const closed = await page.evaluate(() => document.querySelector('#len-set').hidden && window.__minutes.length === 2);
check(closed, 'Esc closes the setter and sends nothing');
const chosenBefore = await page.evaluate(() => document.querySelector('.blocks .row.on')?.dataset.key);
const box = await page.locator('#queue .rank .item[data-unit="q-three"]').boundingBox();
const pitch = await page.evaluate(() => { const p = [...document.querySelectorAll('#queue .rank .item')].map(e => e.getBoundingClientRect().top); return p[1] - p[0]; });
await page.mouse.move(box.x + 60, box.y + box.height / 2);
await page.mouse.down();
const steps = 12, frames = [];
for (let k = 1; k <= steps; k++) {
  // let go between two places, so the drop has a distance to glide
  await page.mouse.move(box.x + 60, box.y + box.height / 2 - 1.6 * pitch * k / steps);
  frames.push(await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('#queue .rank .item')].map(e => [e.dataset.unit, new DOMMatrix(getComputedStyle(e).transform).m42]))));
}
const mid = await page.evaluate(() => ({ held: document.querySelector('#queue .rank .item.held')?.dataset.unit, cursor: getComputedStyle(document.querySelector('#queue .rank .item.held')).cursor }));
await page.waitForTimeout(300);
const slid = await page.evaluate(() => Object.fromEntries([...document.querySelectorAll('#queue .rank .item')].map(e => [e.dataset.unit, new DOMMatrix(getComputedStyle(e).transform).m42])));
check(mid.held === 'q-three' && mid.cursor === 'grabbing', `the pressed job lifts once moved (${JSON.stringify(mid)})`);
const heldPath = frames.map(f => f['q-three']);
check(heldPath.every((y, k) => k === 0 || y <= heldPath[k - 1]) && Math.abs(slid['q-three'] + 1.6 * pitch) < 0.5, `it follows the pointer up (${heldPath.map(Math.round)})`);
check(Math.abs(slid['q-one'] - pitch) < 0.5 && Math.abs(slid['q-two'] - pitch) < 0.5, `the others slide down one place to make room (${JSON.stringify(slid)})`);
await page.mouse.up();
const glide = [];
for (let k = 0; k < 8; k++) {
  glide.push(await page.evaluate(() => { const e = document.querySelector('#queue .rank .item[data-unit="q-three"]'); return new DOMMatrix(getComputedStyle(e).transform).m42; }));
  await page.waitForTimeout(30);
}
const dropped = await rank();
check(dropped === '1:q-three,2:q-one,3:q-two', `let go, it takes the top place and the numbers stay (${dropped})`);
check(glide[0] > 1 && glide.every((y, k) => k === 0 || y <= glide[k - 1] + 0.01) && Math.abs(glide.at(-1)) < 0.5, `the dropped row glides into its place, one way only (${glide.map(y => y.toFixed(1))})`);
const sent = await page.evaluate(() => window.__reorders);
const chosenAfter = await page.evaluate(() => document.querySelector('.blocks .row.on')?.dataset.key);
check(JSON.stringify(sent) === '[["q-three","q-one","q-two"]]' && chosenAfter === chosenBefore, `the PC gets the new order once, and the drop opens no page (${JSON.stringify(sent)} / ${chosenAfter})`);
await page.waitForTimeout(700);
const reread = await rank();
check(reread === '1:q-three,2:q-one,3:q-two', `the PC read again keeps the new order (${reread})`);
await page.screenshot({ path: join(out, 'queue-drag.png'), clip: { x: 0, y: 0, width: 540, height: 780 } });
await page.click('#queue .rank .item[data-unit="q-two"]');
await page.waitForTimeout(400);
const opened = await page.evaluate(() => [document.querySelector('#page .detail h3')?.textContent, document.querySelector('#page .detail .about')?.textContent].join('|'));
check(opened === 'Second bench|Times the second bench.', `a click without a drag opens the job's page, its description under its name (${opened})`);

// The passive tasks after the current one: dragged into another order, sent to next-order, kept on the next reading.
const tasks = () => page.evaluate(() => [...document.querySelectorAll('#passive .rank .place')].filter(p => p.querySelector('.item')).map(p => `${p.querySelector('.num').textContent}:${p.querySelector('.item').dataset.unit}`).join());
const before = await tasks();
check(before === '1:03-noise,2:01-features', `the tasks after the running one are a priority list (${before})`);
const tb = await page.locator('#passive .rank .item[data-unit="01-features"]').boundingBox();
const tp = await page.evaluate(() => { const p = [...document.querySelectorAll('#passive .rank .item')].map(e => e.getBoundingClientRect().top); return p[1] - p[0]; });
await page.mouse.move(tb.x + 60, tb.y + tb.height / 2);
await page.mouse.down();
for (let k = 1; k <= 8; k++) await page.mouse.move(tb.x + 60, tb.y + tb.height / 2 - tp * 0.8 * k / 8);
await page.mouse.up();
await page.waitForTimeout(700);
const after2 = await tasks(), sentTasks = await page.evaluate(() => window.__passiveOrders);
check(after2 === '1:01-features,2:03-noise' && JSON.stringify(sentTasks) === '[["01-features","03-noise"]]', `a drop sends the new order once and the next reading keeps it (${after2} / ${JSON.stringify(sentTasks)})`);
const runningStill = await page.evaluate(() => { const r = document.querySelector('#running [data-key="task 02-net"]'); return `${r?.classList.contains('item')}:${document.querySelector('#passive .rank .num')?.textContent}`; });
check(runningStill === 'false:1', `the running task stays in Running, not draggable, the waiting ones numbered from 1 (${runningStill})`);
await page.screenshot({ path: join(out, 'passive-drag.png'), clip: { x: 0, y: 0, width: 540, height: 780 } });

// Rows move between the lists both ways: a passive task dropped into Priority runs as a job at that place, a waiting
// job dropped into Passive waits for the rotation there. Each move is drawn at once, sent once, and kept on the next
// reading.
const places = id => page.evaluate(id => [...document.querySelectorAll(`#${id} .rank .place`)].filter(p => p.querySelector('.item')).map(p => `${p.querySelector('.num').textContent}:${p.querySelector('.item').dataset.unit}`).join(), id);
const centre = (sel, i) => page.evaluate(([sel, i]) => { const b = document.querySelectorAll(sel)[i].getBoundingClientRect(); return { x: b.x + 60, y: b.y + b.height / 2 }; }, [sel, i]);
async function dragTo(from, toY) {
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  for (let k = 1; k <= 10; k++) await page.mouse.move(from.x, from.y + (toY - from.y) * k / 10);
}
let a = await centre('#passive .rank .item', 1), q1 = await centre('#queue .rank .place', 0), q2 = await centre('#queue .rank .place', 1);
await dragTo(a, (q1.y + q2.y) / 2);
await page.waitForTimeout(300);
const opened2 = await page.evaluate(() => { const f = [...document.querySelectorAll('#queue .rank .item')].map(e => new DOMMatrix(getComputedStyle(e).transform).m42); return f.map(Math.round); });
await page.mouse.up();
const drawn = [await places('queue'), await places('passive')];
check(opened2[0] === 0 && opened2.slice(1).every(y => y > 10), `over Priority, its rows below the pointer slide down to open a place (${opened2})`);
check(drawn[0] === '1:q-three,2:idle-task-03-noise,3:q-one,4:q-two' && drawn[1] === '1:01-features', `a task dropped into Priority shows at once at its place, gone from Passive (${drawn.join(' / ')})`);
await page.waitForTimeout(700);
const kept = [await places('queue'), await places('passive')], moves1 = await page.evaluate(() => JSON.stringify(window.__moves));
check(kept.join(' / ') === drawn.join(' / ') && moves1 === '[["move_to_priority",{"name":"03-noise","names":["q-three","idle-task-03-noise","q-one","q-two"]}]]', `the PC gets the move once and the next reading keeps it (${kept.join(' / ')} / ${moves1})`);
a = await centre('#queue .rank .item', 3);
const p1 = await centre('#passive .rank .place', 0);
await dragTo(a, p1.y - 10);
await page.mouse.up();
const drawn2 = [await places('queue'), await places('passive')];
check(drawn2[0] === '1:q-three,2:idle-task-03-noise,3:q-one' && drawn2[1] === '1:job:q-two,2:01-features', `a waiting job dropped into Passive shows at once at its place there (${drawn2.join(' / ')})`);
await page.waitForTimeout(700);
const kept2 = [await places('queue'), await places('passive')], moves2 = await page.evaluate(() => JSON.stringify(window.__moves.slice(1)));
const waits = await page.evaluate(() => consumers(window.__reply.pc).find(c => c.id === 'q-two').state);
check(kept2.join(' / ') === drawn2.join(' / ') && moves2 === '[["move_to_passive",{"unit":"q-two","names":["job:q-two","01-features"]}]]' && waits === 'queued',
  `the PC gets it once, the next reading keeps it, and a job waiting for the rotation counts as queued, not running (${kept2.join(' / ')} / ${moves2} / ${waits})`);
await page.screenshot({ path: join(out, 'queue-move.png'), clip: { x: 0, y: 0, width: 540, height: 780 } });

// Each row's text sits on the row's vertical middle.
const offCentre = await page.evaluate(() => [...document.querySelectorAll(".nav .row:not(:has(.sub))")].filter(row => row.offsetParent).map(row => {
  const r = row.getBoundingClientRect(), t = row.querySelector('.name').getBoundingClientRect();
  return Math.abs((t.top + t.bottom) / 2 - (r.top + r.bottom) / 2);
}));
check(offCentre.length && Math.max(...offCentre) <= 0.5, `each row's name is centred on the row (off by ${offCentre.map(x => x.toFixed(1))} px)`);

// A right click on a row asks before it deletes it: Keep sends nothing, Delete sends it once.
const ask = () => page.evaluate(() => [document.querySelector('#ask').hidden, document.querySelector('#ask p').textContent, window.__moves.length]);
await page.click('#queue .rank .item[data-unit="q-one"]', { button: 'right' });
const asked = await ask();
check(!asked[0] && /^Cancel the waiting job /.test(asked[1]) && asked[2] === 2, `a right click on a waiting job asks first and sends nothing (${asked})`);
await page.click('#ask .keep');
await page.waitForTimeout(300);
const kept3 = [await ask(), await places('queue')];
check(kept3[0][0] && kept3[0][2] === 2 && kept3[1] === '1:q-three,2:idle-task-03-noise,3:q-one', `Keep closes it and the row stays (${kept3.flat()})`);
await page.click('#queue .rank .item[data-unit="q-one"]', { button: 'right' });
await page.click('#ask .drop');
const gone = await places('queue');
check(gone === '1:q-three,2:idle-task-03-noise', `Delete takes the waiting job out at once (${gone})`);
await page.click('#passive .rank .item[data-unit="01-features"]', { button: 'right' });
const asked2 = await ask();
await page.waitForTimeout(200);
await page.screenshot({ path: join(out, 'queue-delete.png'), clip: { x: 0, y: 0, width: 540, height: 780 } });
await page.click('#ask .drop');
await page.waitForTimeout(700);
const removed = [await places('queue'), await places('passive'), await page.evaluate(() => JSON.stringify(window.__moves.slice(2)))];
check(/out of the rotation\? Its folder stays\.$/.test(asked2[1]) && removed[0] === '1:q-three,2:idle-task-03-noise' && removed[1] === '1:job:q-two' && removed[2] === '[["remove_row",{"name":"job:q-one"}],["remove_row",{"name":"01-features"}]]',
  `a passive task leaves the rotation the same way, each delete sent once and kept on the next reading (${asked2[1]} / ${removed.join(' / ')})`);

// The PC not answering: the status says so and the reason shows.
await page.evaluate(() => { window.__reply = { host: 'mr-pc', pc: null, unreachable: { reason: 'ssh: connect to host mr-pc port 22: Operation timed out', pc: ['tailnet: mr-pc offline, last seen 12 min ago'] } }; });
await page.keyboard.press('Meta+r');
await page.waitForTimeout(700);
const down = await page.evaluate(() => [document.querySelector('#status').className, document.querySelector('.down .why')?.textContent, [...document.querySelectorAll('#alerts [role=alert]')].map(e => e.textContent).join()]);
check(down[0].includes('down') && /timed out/.test(down[1] ?? '') && down[2].includes('does not answer'), `unreachable PC: red status, reason and alert (${down})`);
await page.evaluate(() => document.querySelector('#page').scrollTo(0, 0));
await page.screenshot({ path: join(out, 'down.png') });

check(!errors.length, `no page error (${errors.join(' | ')})`);
await browser.close();
console.log(fails.length ? `${fails.length} failed` : 'all passed', '->', out);
process.exit(fails.length ? 1 : 0);

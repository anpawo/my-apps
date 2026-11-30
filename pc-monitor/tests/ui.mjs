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
      models: [{ name: 'Qwen3.6-35B-A3B-Q4_K_M.gguf', size: 22 * G }], ports: [8080], alias: 'qwen', pid: 1 },
    { unit: 'llama-gemma4', description: '', active: 'active', sub: 'running', since: now - 2000, restarts: 20, rss: 750e6, gpu: 104e6,
      models: [{ name: 'gemma-4-26B-A4B-it-Q4_K_M.gguf', size: 16 * G }, { name: 'gemma-4-assistant.Q8_0.gguf', size: G / 2 }], ports: [8090], alias: 'gemma', pid: 2 },
    { unit: 'ollama', description: '', active: 'active', sub: 'running', since: now - 9000, restarts: 0, rss: 100, gpu: 0, models: [], ports: [], alias: null, pid: 3 }],
  jobs: [
    { unit: 'heretic', description: '[systemd-run] /srv/bench/heretic.sh', script: '/srv/bench/heretic.sh', since: now - 6600, pid: 10, rss: 27e6, gpu: 0,
      waits: [], stops: ['llama-cpp', 'llama-gemma4'], models: [{ name: 'gemma-assistant.Q8_0.gguf', size: G / 2 }, { name: 'heretic.gguf', size: 16 * G, partial: true }],
      ports: [8091], phase: { kind: 'download', what: 'heretic.gguf.part' }, log: { path: '/srv/bench/heretic.log', lines: ['00:12 downloading heretic.gguf'], mtime: now - 60 }, processes: 2 },
    { unit: 'np2', description: '[systemd-run] /srv/bench/np2.sh', script: '/srv/bench/np2.sh', since: now - 3000, pid: 11, rss: 8e6, gpu: 0,
      waits: ['heretic'], stops: ['llama-cpp', 'llama-gemma4'], models: [{ name: 'Qwen.gguf', size: 22 * G }, { name: 'gemma.gguf', size: 16 * G }, { name: 'gemma-assistant.Q8_0.gguf', size: G / 2 }],
      ports: [8091], phase: null, log: null, processes: 2 }],
  loose: [
    { pid: 20, since: now - 4000, args: 'bash -c aria2c', rss: 21e6, gpu: 0, phase: { kind: 'download', what: 'big.gguf.part' }, models: [{ name: 'big.gguf', size: 20 * G }], ports: [], log: null },
    { pid: 21, since: now - 1500, args: 'bash -c atsa', rss: 286e6, gpu: 0, phase: { kind: 'process', what: '/home/u/atsa/venv/bin/python3 /home/u/atsa/venv/bin/atsa run --symbols X' },
      models: [], ports: [], log: { path: '/x/run2.log', lines: ['gen 1'], mtime: now - 100 } }],
  ssh: [], downloads: [{ name: 'big.gguf', mtime: now - 30, total: 20 * G, done: 9 * G }, { name: 'heretic.gguf', mtime: now - 20, total: 16 * G, done: 15.98 * G }],
  models: [], clients: [{ port: 8080, peer: '100.64.0.2' }], ollama: [], rotation: null,
  history: [{ unit: 'mtp-np2', description: '[systemd-run] /srv/bench/mtp-np2.sh', start: now - 1800, end: now - 1560, result: 'ok', log: { lines: ['done: 41.2 tok/s'] } },
    { unit: 'gemma4-heretic', description: '[systemd-run] /srv/bench/gemma4-heretic.sh', start: now - 9000, end: now - 1700, result: 'exit-code', log: { lines: ['00:41 download failed'] } },
    { unit: 'run-p2596570-i6790487', description: '/run/wfv-low.sh', start: now - 900, end: now - 899, result: 'exit-code', log: null },
    { unit: 'nixos-rebuild-switch-to-configuration', description: 'switch', start: now - 800, end: now - 798, result: 'ok', log: null }],
  space: { at: now - 120, mounts: { '/': [{ path: '/', size: 100 * G }, { path: '/srv', size: 80 * G }, { path: '/srv/models', size: 80 * G }, { path: '/nix', size: 9 * G }, { path: '/nix/store', size: 9 * G }, { path: '/home/u', size: 0.5 * G }] },
    models: [{ path: '/srv/models/old.gguf', size: 6 * G }, { path: '/srv/models/gemma-4-26B-A4B-it-Q4_K_M.gguf', size: 16 * G }] },
  gpu: { name: 'RTX', total: 6 * G, used: 236e6, util: 0, procs: [{ pid: 1, bytes: 113e6 }] },
};
const ps = [
  '  101 01:49 /usr/bin/ssh ssh -N -o ExitOnForwardFailure=yes -R 8765:127.0.0.1:8765 mr-pc',
  '  102 05:00 /usr/bin/ssh ssh -o ControlPath=/tmp/pcmonitor-%C mr-pc python3 -',
  '  103 2-01:00:00 /opt/python3.12 /opt/python3.12 -u /x/fischer-entry/forever.py',
  '  104 00:01 /bin/zsh zsh -c echo forever.py',
  '  105 00:10 /usr/bin/ssh ssh -o BatchMode=yes mr-pc uptime'].join('\n');

const browser = await webkit.launch();
const page = await browser.newPage({ viewport: { width: 1080, height: 780 }, deviceScaleFactor: 2 });
const errors = [];
page.on('pageerror', e => errors.push(e.message));
page.on('console', m => m.type() === 'error' && errors.push(m.text()));
await page.addInitScript(({ pc, ps }) => {
  window.__reply = { host: 'mr-pc', pc, ps, marker: 'pcmonitor', ideas: '# Ideas\n\nformat line\n- 30/11 Qwen heretic on the test: compare with 64/74\n- try ngram drafts\n' };
  window.__TAURI__ = { core: { invoke: async cmd => {
    if (cmd !== 'read_pc') throw new Error(`unknown command ${cmd}`);
    return structuredClone(window.__reply);
  } } };
}, { pc, ps });
await page.route('http://pcmon.test/**', r => {
  const file = new URL(r.request().url()).pathname.slice(1) || 'index.html';
  const type = { html: 'text/html', css: 'text/css', js: 'text/javascript' }[file.split('.').pop()];
  r.fulfill({ body: readFileSync(join(ui, file)), contentType: type });
});
await page.goto('http://pcmon.test/index.html');
await page.waitForSelector('#s-now .item');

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
    mac: macProcesses(window.__reply.ps, 'pcmonitor'), etime: [elapsedSeconds('2-01:00:05'), elapsedSeconds('01:49')],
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
check(JSON.stringify(logic.mac.map(m => m.pid)) === '[101,103]' && logic.mac[0].what === 'ssh tunnel -R 8765:127.0.0.1:8765',
  'the Mac side lists tunnels and forever.py, not this app\'s ssh, a shell or a one-off ssh');
check(logic.etime.join() === '176405,109', 'ps elapsed time in seconds');

// The page drawn from that reading.
await page.waitForTimeout(1200);
const seen = await page.evaluate(() => ({
  cards: [...document.querySelectorAll('#nav .row')].map(c => `${c.querySelector('.name').textContent}:${c.querySelector('.fig').textContent}`),
  warns: [...document.querySelectorAll('#alerts [role=alert]')].map(e => e.textContent),
  pill: document.querySelector('#status').textContent,
  now: [...document.querySelectorAll('#s-now .item .pill')].map(p => p.textContent),
  next: [...document.querySelectorAll('#s-next .item .pill')].map(p => p.textContent),
  lead: document.querySelector('#s-next .lead')?.textContent,
  stacks: [...document.querySelectorAll('#s-memory .stack-head b, #s-disk .stack-head b')].map(b => b.textContent),
  folders: [...document.querySelectorAll('#s-disk .stack:first-child li .who')].map(b => b.textContent),
  files: [...document.querySelectorAll('#s-disk .files li .what')].map(b => b.textContent),
  more: document.querySelector('#s-history .empty.small')?.textContent,
  ideas: [...document.querySelectorAll('#s-ideas .item')].map(e => [e.querySelector('b').textContent, e.querySelector('.detail').textContent, e.querySelector('p')?.textContent ?? ''].join('|')),
  gauges: document.querySelectorAll('#gauges .gauge').length,
  ended: [...document.querySelectorAll('#s-history .item .pill')].map(p => p.textContent),
  overflow: document.documentElement.scrollWidth > innerWidth,
}));
check(seen.cards.join() === 'Running now:3,Up next:1,Ideas:2,Memory:19%,Disks:84%,Model servers:3,Finished today:2,This Mac:2', `side panel rows and their counts (${seen.cards})`);
check(seen.warns.join() === 'Jobs run outside the one queue', `an alert over the rows when more than one job works (${seen.warns})`);
check(/^mr-pc up 2 h 30 min · load 0.42 on 16 CPUs/.test(seen.pill), `the status line says the PC is up, how long and its load (${seen.pill})`);
check(seen.now.join() === 'Job,Outside the queue,Outside the queue', `what runs now: the job and both loose processes, no server awake (${seen.now})`);
check(seen.next.join() === 'Queued' && /^Room for one more model of up to/.test(seen.lead ?? ''), `up next: the queued job fits, then the room left (${seen.next} / ${seen.lead})`);
check(seen.stacks.join() === 'RAM,VRAM (RTX),System SSD (/),Model files', `memory and disk split bars (${seen.stacks})`);
check(seen.folders.join() === '/srv/models,/nix/store,Everything else', `the SSD's biggest folders, small ones folded (${seen.folders})`);
check(seen.files.join() === 'SSD · loaded by gemma :8090,SSD · no server or job loads it', `each model file says where it is and who uses it (${seen.files})`);
check(seen.ideas.join() === 'Qwen heretic on the test|added 30/11|compare with 64/74,try ngram drafts||', `ideas: title, date and why from each list line, prose skipped (${seen.ideas})`);
check(/2 system steps/.test(seen.more ?? ''), `system steps are counted, not listed (${seen.more})`);
check(seen.gauges === 5 && !seen.overflow, `five gauges, nothing wider than the window (${seen.gauges})`);
check(seen.ended.join() === 'Done,Failed', `finished jobs newest first, a failure in red (${seen.ended})`);
await page.screenshot({ path: join(out, 'page.png') });

// A row clicked scrolls its section to the top and is chosen.
await page.click('#nav .row[data-key="history"]');
await page.waitForTimeout(900);
const chosen = await page.evaluate(() => [document.querySelector('#nav .row.on')?.dataset.key, Math.round(document.querySelector('#page').scrollTop)]);
check(chosen[0] === 'history' && chosen[1] > 0, `Finished today clicked: the page scrolls to it and its row stays chosen (${chosen})`);

// A second reading with a job gone and a download moved changes rows in place, without an error.
await page.evaluate(() => { window.__reply.pc.loose.pop(); window.__reply.pc.downloads[0].done += GiB; window.__reply.pc.now += 10; });
await page.keyboard.press('Meta+r');
await page.waitForTimeout(600);
const after = await page.evaluate(() => [document.querySelectorAll('#s-now .item').length, document.querySelector('#nav .row[data-key="now"] .fig').textContent]);
check(after[0] === 2 && after[1] === '2', `⌘R reads again: the gone job leaves the list and its row counts 2 (${after})`);

// The PC not answering: the status says so, the reason shows, the Mac section stays.
await page.evaluate(() => { window.__reply = { host: 'mr-pc', pc: null, unreachable: { reason: 'ssh: connect to host mr-pc port 22: Operation timed out', pc: ['tailnet: mr-pc offline, last seen 12 min ago'] }, ps: '', marker: 'pcmonitor' }; });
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

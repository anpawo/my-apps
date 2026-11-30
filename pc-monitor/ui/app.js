// Reads the PC every 10 s through the Rust side's read_pc, then draws the side bar and the page from it.
const REFRESH_MS = 10000;
const TICK_MS = 1000;
// The side bar's chosen row follows the section whose title is within this many pixels of the page's top.
const SPY_OFFSET = 48;
// After a row is clicked the page scrolls to its section: the spy waits this long so the choice does not visit the
// sections passed on the way.
const SPY_HOLD_MS = 700;
let spyHeld = 0;
// Share of a gauge above which it turns orange, then red.
const GAUGE_WARN = .75, GAUGE_FULL = .9;
// A holder of memory or a folder under this is folded into "Everything else".
const MEMORY_SHOWN = 256 * 1048576;
const FOLDER_SHOWN = GiB;
// A disk lists this many of its biggest folders; the data disk this many model files. The SSD lists all its models.
const FOLDERS_SHOWN = 6;
const MODEL_FILES_SHOWN = 4;
// The probe measures the folders this often (SPACE_TTL_S in probe.py).
const SPACE_EVERY_S = 600;
// Finished jobs listed before the rest is counted in one line.
const HISTORY_SHOWN = 8;
// The colours of a split bar's parts, in order of size.
const PARTS = ['#4c8dff', '#34d399', '#fbbf24', '#c084fc', '#f472b6', '#22d3ee', '#fb923c', '#a3e635'];
const FILL = { green: '#88cb9e', yellow: '#e3be3b', orange: '#e28e4f', red: '#e2828a', blue: '#86b3de', grey: '#afb2b7', slate: '#a4b3c7' };

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const $ = s => document.querySelector(s);
const esc = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

const state = { ideas: [], snap: null, unreachable: null, mac: [], host: 'mr-pc', updated: null, loading: false, readings: {}, rates: {} };

// m:ss, then h:mm:ss past an hour (the status line's own clock).
function elapsed(ms) {
  const s = Math.max(0, Math.floor(ms / 1000)), m = Math.floor((s % 3600) / 60), rest = String(s % 60).padStart(2, '0');
  return s >= 3600 ? `${Math.floor(s / 3600)}:${String(m).padStart(2, '0')}:${rest}` : `${m}:${rest}`;
}

const pill = (word, fill) => `<span class="pill" style="--fill: ${FILL[fill]}"><span>${esc(word)}</span></span>`;

function row({ pill: p, name, detail = '', lines = [], mono = '', bar = null }) {
  return `<div class="item">${p ? pill(...p) : '<span></span>'}<div class="what">
    <div class="top"><b>${esc(name)}</b><span class="detail">${esc(detail)}</span></div>
    ${lines.filter(Boolean).map(l => `<p>${esc(l)}</p>`).join('')}
    ${bar != null ? `<div class="meter"><i style="width: ${(Math.min(1, bar) * 100).toFixed(1)}%"></i></div>` : ''}
    ${mono ? `<code>${esc(mono)}</code>` : ''}</div></div>`;
}

function downloadText(name, s) {
  const bare = name.replace('.part', ''), d = s.downloads.find(x => x.name === bare);
  if (!d) return `downloading ${bare}`;
  const stopped = d.active === false;
  let text = `${stopped ? 'stopped' : 'downloading'} ${bare}`;
  if (d.total > 0) text += `: ${(d.done / d.total * 100).toFixed(1)} % of ${gb(d.total)}`;
  if (stopped) return text + ', no aria2c writes it any more';
  const r = state.rates[bare];
  if (r) text += ` · ${(r.perSecond / 1e6).toFixed(1)} MB/s` + (r.left != null ? ` · ${duration(r.left)} left` : '');
  return text;
}

function phaseText(p, s) {
  if (!p) return null;
  const step = p.since != null ? ` (this step ${since(p.since, s.now)})` : '';
  if (p.kind === 'download') return downloadText(p.what, s);
  if (p.kind === 'model') return `llama-server on ${p.what}${step}`;
  return `runs ${commandName(p.what)}${step}`;
}

// ---- Sections: each returns its trailing note, its rows (keyed), and its side panel row's count, colour and line.

// RAM and VRAM a thing holds now, for a row's right side.
const holds = c => !c ? '' : [c.ram >= MEMORY_SHOWN && `${gb(c.ram)} RAM`, c.vram >= MEMORY_SHOWN && `${gb(c.vram)} VRAM`].filter(Boolean).join(' · ');
const serverName = svc => [svc.alias ?? svc.unit, svc.ports.map(x => ':' + x).join(' ')].filter(Boolean).join(' ');

function nowSection(s, list) {
  const byId = new Map(list.map(c => [c.id, c])), busy = working(list), rows = [];
  if (busy.length > 1) rows.push(['warn', `<p class="lead orange">${busy.length} jobs run at the same time, against the one queue: ${esc(busy.map(c => c.id).join(', '))}</p>`]);
  for (const job of s.jobs) {
    const c = byId.get(job.unit);
    if (c?.state === 'queued') continue;
    const lines = [phaseText(job.phase, s)];
    if (job.stops.length) lines.push(`stops ${job.stops.join(', ')} while it runs`);
    rows.push(['job ' + job.unit, row({ pill: ['Job', 'green'], name: job.unit, detail: [since(job.since, s.now), holds(c)].filter(Boolean).join(' · '),
      lines, mono: job.log?.lines.at(-1) ?? job.script })]);
  }
  for (const l of s.loose) {
    const name = looseName(l);
    rows.push(['loose ' + l.pid, row({ pill: ['Outside the queue', 'orange'], name, detail: [since(l.since, s.now), holds(byId.get(name))].filter(Boolean).join(' · '),
      lines: [l.phase.kind === 'download' ? downloadText(l.phase.what, s) : `started over ssh with nohup (pid ${l.pid})`], mono: l.log?.lines.at(-1) })]);
  }
  for (const c of s.ssh) rows.push(['ssh ' + c.pid, row({ pill: ['Over ssh', 'blue'], name: commandName(c.args), detail: `${since(c.since, s.now)} · ${gb(c.rss)} RAM`, mono: c.args })]);
  const loaded = s.services.filter(svc => byId.get(svc.unit)?.state === 'loaded');
  for (const svc of loaded) {
    const users = s.clients.filter(x => svc.ports.includes(x.port)).map(x => x.peer);
    rows.push(['svc ' + svc.unit, row({ pill: ['Model loaded', 'blue'], name: serverName(svc), detail: holds(byId.get(svc.unit)),
      lines: [`${svc.models.map(m => m.name).join(' + ')}`, users.length ? `answering ${users.join(', ')}` : 'waiting for requests, drops the model when idle'] })]);
  }
  for (const m of s.ollama ?? []) rows.push(['ollama ' + m.name, row({ pill: ['Model loaded', 'blue'], name: `ollama ${m.name}`, detail: `${gb(m.size)} · ${gb(m.vram)} on the GPU` })]);
  const count = s.jobs.length - list.filter(c => c.state === 'queued').length + s.loose.length + s.ssh.length;
  if (!rows.length) rows.push(['none', '<p class="empty">Nothing runs: the PC is idle. The model servers below load their model on the first request.</p>']);
  const color = busy.length > 1 || s.loose.length ? 'orange' : count ? 'green' : 'grey';
  return { note: '', rows, count, color,
    sub: count ? busy.map(c => c.id).join(', ') : loaded.length ? `idle, ${loaded.length} model loaded` : 'the PC is idle' };
}

function nextSection(s, list) {
  const rows = [], cap = capacity(s), left = room(s, list);
  for (const c of list.filter(x => x.state === 'queued')) {
    const job = s.jobs.find(j => j.unit === c.id), free = roomFor(s, list, c);
    const fit = free >= c.need ? `needs ${gb(c.need)} at its peak, ${gb(free)} will be free: fits`
      : `needs ${gb(c.need)} at its peak, only ${gb(free)} will be free: the PC would swap`;
    rows.push(['job ' + c.id, row({ pill: free >= c.need ? ['Queued', 'grey'] : ['Will not fit', 'red'], name: c.id, detail: `queued ${since(job.since, s.now)}`,
      lines: [`starts when ${c.waits.join(', ')} ends`, fit], mono: job.script })]);
  }
  if (!rows.length) rows.push(['none', '<p class="empty">Nothing queued.</p>']);
  rows.push(['room', left > 0
    ? `<p class="lead green">Room for one more model of up to ${gb(left)} beside what is loaded and running now</p>`
    : `<p class="lead orange">No room for another model: what is loaded and running needs ${gb(-left)} more than the PC has</p>`]);
  const n = list.filter(x => x.state === 'queued').length;
  return { note: `RAM + VRAM ${gb(cap)}, ${gb(SYSTEM_RESERVE)} kept for the system`, rows, count: n, color: n ? 'blue' : 'grey',
    sub: n ? `next: ${list.find(x => x.state === 'queued').id}` : 'nothing queued' };
}

// A bar split between what holds the memory, then the list of them with their share.
function stack(title, total, parts) {
  const shown = parts.filter(p => p.bytes > 0);
  const used = sum(shown.map(p => p.bytes));
  const bar = shown.map((p, i) => `<i style="width: ${(p.bytes / Math.max(1, total) * 100).toFixed(2)}%; background: ${PARTS[i % PARTS.length]}"></i>`).join('');
  const list = shown.map((p, i) => `<li><span class="dot" style="background: ${PARTS[i % PARTS.length]}"></span><span class="who">${esc(p.name)}</span>
    <span class="what">${esc(p.what ?? '')}</span><b>${gb(p.bytes)}</b></li>`).join('');
  return `<div class="stack"><div class="stack-head"><b>${esc(title)}</b><span>${gb(used)} of ${gb(total)} used · ${gb(Math.max(0, total - used))} free</span></div>
    <div class="stack-bar">${bar}</div><ul>${list}</ul></div>`;
}

const kindText = { server: 'model server', job: 'job', loose: 'outside the queue' };

function memorySection(s, list) {
  const m = s.memory, used = m.total - m.available;
  const holders = list.filter(c => c.state !== 'queued');
  const ram = holders.filter(c => c.ram >= MEMORY_SHOWN).map(c => ({ name: c.id, what: kindText[c.kind], bytes: c.ram }))
    .concat(s.ssh.filter(c => c.rss >= MEMORY_SHOWN).map(c => ({ name: commandName(c.args), what: 'over ssh', bytes: c.rss })))
    .sort((a, b) => b.bytes - a.bytes);
  ram.push({ name: 'Everything else', what: 'system, services, desktop', bytes: Math.max(0, used - sum(ram.map(p => p.bytes))) });
  const rows = [['ram', stack('RAM', m.total, ram)]];
  if (s.gpu) {
    const vram = holders.filter(c => c.vram >= MEMORY_SHOWN).map(c => ({ name: c.id, what: kindText[c.kind], bytes: c.vram })).sort((a, b) => b.bytes - a.bytes);
    vram.push({ name: 'Everything else', what: 'driver and other processes', bytes: Math.max(0, s.gpu.used - sum(vram.map(p => p.bytes))) });
    rows.push(['vram', stack(`VRAM (${s.gpu.name})`, s.gpu.total, vram)]);
  }
  if (m.swap_used >= MEMORY_SHOWN) rows.push(['swap', `<p class="lead orange">${gb(m.swap_used)} of ${gb(m.swap_total)} swap in use: the PC ran short of RAM</p>`]);
  const share = used / Math.max(1, m.total);
  return { note: '', rows, count: `${Math.round(share * 100)}%`, color: share >= GAUGE_FULL ? 'red' : share >= GAUGE_WARN ? 'orange' : 'green',
    sub: `${gb(used)} of ${gb(m.total)} RAM` };
}

const diskName = mount => mount === '/' ? 'System SSD (/)' : `Data disk (${mount})`;

function diskSection(s) {
  const rows = [], sp = s.space, users = new Map();
  for (const svc of s.services) for (const m of svc.models) users.set(m.name, [...(users.get(m.name) ?? []), serverName(svc)]);
  for (const j of s.jobs) for (const m of j.models) users.set(m.name, [...(users.get(m.name) ?? []), j.unit]);
  for (const d of s.disks) {
    const used = d.total - d.free;
    // du's second level (/srv/models, /nix/store…) names what fills the disk; its parents would count it twice
    const depth = p => p.split('/').filter(Boolean).length - d.mount.split('/').filter(Boolean).length;
    const dirs = (sp?.mounts?.[d.mount] ?? []).filter(x => depth(x.path) === 2 && x.size >= FOLDER_SHOWN).sort((a, b) => b.size - a.size).slice(0, FOLDERS_SHOWN);
    const parts = dirs.map(x => ({ name: x.path, bytes: x.size }));
    if (sp?.mounts?.[d.mount]) parts.push({ name: 'Everything else', bytes: Math.max(0, used - sum(parts.map(p => p.bytes))) });
    else parts.push({ name: 'Measuring what fills it…', bytes: used });
    rows.push(['disk ' + d.mount, stack(diskName(d.mount), d.total, parts)]);
  }
  const files = [...(sp?.models ?? [])].sort((a, b) => b.size - a.size);
  const diskOf = f => s.disks.filter(d => f.path.startsWith(d.mount)).sort((a, b) => b.mount.length - a.mount.length)[0]?.mount;
  if (files.length) {
    const fileRow = f => {
      const name = base(f.path), by = users.get(name), d = diskOf(f);
      return `<li><span class="who">${esc(name)}</span><span class="what">${esc(d === '/' ? 'SSD' : d ?? '')} · ${esc(by ? `loaded by ${by.join(', ')}` : 'no server or job loads it')}</span><b>${gb(f.size)}</b></li>`;
    };
    let list = '';
    for (const d of s.disks) {
      const here = files.filter(f => diskOf(f) === d.mount), shown = d.mount === '/' ? here : here.slice(0, MODEL_FILES_SHOWN), rest = here.slice(shown.length);
      list += shown.map(fileRow).join('');
      if (rest.length) list += `<li><span class="who muted">${rest.length} more on ${esc(d.mount)}</span><span class="what"></span><b>${gb(sum(rest.map(f => f.size)))}</b></li>`;
    }
    rows.push(['models', `<div class="stack"><div class="stack-head"><b>Model files</b><span>${files.length} files, ${gb(sum(files.map(f => f.size)))}</span></div><ul class="files">${list}</ul></div>`]);
  }
  if (sp) rows.push(['measured', `<p class="empty small">Folders measured ${clock(sp.at, s.now)}, every ${Math.round(SPACE_EVERY_S / 60)} min</p>`]);
  const ssd = s.disks.find(d => d.mount === '/') ?? s.disks[0], share = ssd ? 1 - ssd.free / Math.max(1, ssd.total) : 0;
  return { note: '', rows, count: ssd ? `${Math.round(share * 100)}%` : '', color: share >= GAUGE_FULL ? 'red' : share >= GAUGE_WARN ? 'orange' : 'green',
    sub: ssd ? `SSD ${gb(ssd.free)} free` : 'not read' };
}

function serverState(svc, c, s) {
  const stopper = s.jobs.find(j => j.stops.includes(svc.unit) && j.phase != null);
  if (svc.active !== 'active' && stopper) return [['Stopped', 'grey'], `stopped while ${stopper.unit} runs`];
  if (svc.active === 'activating') return [['Starting', 'orange'], 'loading its model'];
  if (svc.active === 'failed') return [['Failed', 'red'], 'crashed, systemd gave up on it'];
  if (svc.active !== 'active') return [['Off', 'grey'], 'not running'];
  if (c?.state === 'loaded') return [['Loaded', 'blue'], 'model in memory, answers at once'];
  if (c?.state === 'sleeping') return [['Asleep', 'grey'], 'loads its model on the first request'];
  return [['Up', 'green'], ''];
}

function serversSection(s, list) {
  const rows = s.services.map(svc => {
    if (svc.unit === 'idle-rotation' && s.rotation) {
      const r = s.rotation, busy = /busy:|yielded/.test(r.last ?? '');
      return ['svc ' + svc.unit, row({ pill: r.hold ? ['Held', 'orange'] : busy ? ['Waiting', 'grey'] : ['Working', 'green'], name: 'Idle rotation',
        detail: `task ${r.task ?? '?'} of ${r.tasks}`, lines: [r.hold ? 'held by hand (HOLD file)' : busy ? 'runs research tasks when the PC is free; waits while a model or job holds the GPU' : 'runs a research task while the PC is free'] })];
    }
    if (svc.unit === 'ollama') {
      const loaded = s.ollama ?? [];
      return ['svc ' + svc.unit, row({ pill: s.ollama == null ? ['Not answering', 'red'] : loaded.length ? ['Loaded', 'blue'] : ['Asleep', 'grey'], name: 'ollama :11434',
        detail: since(svc.since, s.now), lines: [loaded.length ? loaded.map(m => m.name).join(', ') : 'no model loaded'] })];
    }
    const c = list.find(x => x.id === svc.unit), [p, what] = serverState(svc, c, s), lines = [what];
    if (svc.models.length) lines.push(`${svc.models.map(m => m.name).join(' + ')} · ${gb(sum(svc.models.map(m => m.size ?? 0)))}`);
    if (svc.restarts > 0) lines.push(`restarted ${svc.restarts} times since boot`);
    return ['svc ' + svc.unit, row({ pill: p, name: svc.models.length ? serverName(svc) : svc.unit, detail: since(svc.since, s.now), lines })];
  });
  const loaded = list.filter(c => c.kind === 'server' && c.state === 'loaded').length, asleep = list.filter(c => c.kind === 'server' && c.state === 'sleeping').length;
  const hurt = s.services.some(x => x.active === 'failed');
  return { note: '', rows, count: s.services.length, color: hurt ? 'red' : 'green', sub: `${loaded} loaded, ${asleep} asleep` };
}

// Downloads no job or loose process already shows as its step.
function downloadsRows(s) {
  const shown = new Set([...s.jobs.map(j => j.phase), ...s.loose.map(l => l.phase)].filter(p => p?.kind === 'download').map(p => p.what.replace('.part', '')));
  return s.downloads.filter(d => !shown.has(d.name)).map(d => ['dl ' + d.name, row({ pill: d.active === false ? ['Stopped', 'orange'] : ['Downloading', 'blue'], name: d.name,
    lines: [downloadText(d.name, s).replace(/^\S+ \S+: ?/, '')], bar: d.done / Math.max(1, d.total ?? d.done) })]);
}

function historySection(s) {
  const done = [...s.history].sort((a, b) => b.end - a.end), mine = done.filter(p => !systemStep(p.unit)), steps = done.length - mine.length;
  const rows = mine.slice(0, HISTORY_SHOWN).map(p => [`run ${p.unit} ${p.start}`, row({ pill: p.result === 'ok' ? ['Done', 'green'] : ['Failed', 'red'], name: p.unit,
    detail: `${clock(p.start, s.now)} to ${clock(p.end, s.now)} · ${duration(p.end - p.start)}`,
    lines: [p.log?.lines.at(-1) ? `last log line: ${p.log.lines.at(-1)}` : p.result !== 'ok' && `ended with ${p.result}`] })]);
  if (!rows.length) rows.push(['none', '<p class="empty">No job finished in the last 24 h</p>']);
  const more = mine.length - HISTORY_SHOWN;
  const tail = [more > 0 && `${more} older ${more > 1 ? 'jobs' : 'job'}`, steps && `${steps} system ${steps > 1 ? 'steps' : 'step'} (NixOS rebuilds, agents' quick checks)`].filter(Boolean);
  if (tail.length) rows.push(['more', `<p class="empty small">Not shown: ${esc(tail.join(', '))}</p>`]);
  const failed = mine.filter(p => p.result !== 'ok').length;
  return { note: 'last 24 h', rows, count: mine.length, color: failed ? 'red' : mine.length ? 'green' : 'grey',
    sub: failed ? `${failed} failed` : mine.length ? 'all ended well' : 'none' };
}

function ideasSection(ideas) {
  const rows = ideas.map((x, i) => [`idea ${i} ${x.title}`, row({ pill: ['Idea', 'slate'], name: x.title, detail: x.date && `added ${x.date}`, lines: [x.why] })]);
  if (!rows.length) rows.push(['none', '<p class="empty">No idea waiting</p>']);
  return { note: 'ai-research/pc-big-models/ideas.md', rows, count: ideas.length, color: ideas.length ? 'blue' : 'grey', sub: ideas[0]?.title ?? 'none' };
}

function macSection(mac) {
  const rows = mac.map(m => ['mac ' + m.pid, row({ name: m.what, detail: `pid ${m.pid} · for ${m.elapsed}` })]);
  if (!rows.length) rows.push(['none', '<p class="empty">No tunnel or job on this Mac talks to the PC</p>']);
  return { note: '', rows, count: mac.length, color: mac.length ? 'blue' : 'grey', sub: mac.length ? 'tunnels and jobs to the PC' : 'nothing' };
}

function withDownloads(r, s) {
  const dl = downloadsRows(s);
  if (!dl.length) return r;
  const rows = r.rows.filter(x => x[0] !== 'none');
  return { ...r, rows: [...rows, ...dl] };
}

const SECTIONS = [
  { id: 'now', title: 'Running now', make: (s, l) => withDownloads(nowSection(s, l), s) },
  { id: 'next', title: 'Up next', make: (s, l) => nextSection(s, l) },
  { id: 'ideas', title: 'Ideas to try', card: 'Ideas', make: () => ideasSection(state.ideas), always: true },
  { id: 'memory', title: 'What uses the memory', card: 'Memory', make: (s, l) => memorySection(s, l) },
  { id: 'disk', title: 'What fills the disks', card: 'Disks', make: s => diskSection(s) },
  { id: 'servers', title: 'Model servers', make: (s, l) => serversSection(s, l) },
  { id: 'history', title: 'Finished today', make: s => historySection(s) },
  { id: 'mac', title: 'This Mac', make: () => macSection(state.mac), always: true },
];

// ---- Drawing

// Puts the keyed items in the box in order: an unchanged one stays as it is, a changed one is swapped in place, a
// new one fades in, a gone one is removed.
const drawn = new WeakMap();
function patch(box, items, fade) {
  const old = new Map([...box.children].map(e => [e.dataset.key, e]));
  let prev = null;
  for (const [key, html] of items) {
    let el = old.get(key);
    old.delete(key);
    if (!el || drawn.get(el) !== html) {
      const t = document.createElement('template');
      t.innerHTML = html.trim();
      const fresh = t.content.firstElementChild;
      fresh.dataset.key = key;
      drawn.set(fresh, html);
      const added = !el;
      if (el) el.replaceWith(fresh);
      el = fresh;
      if (el.previousElementSibling !== prev || el.parentNode !== box) prev ? prev.after(el) : box.prepend(el);
      // animated once in the page: WebKit leaves an animation started on a detached element pending for good
      if (added && fade && !still()) el.animate([{ opacity: 0, transform: 'translateY(-4px)' }, { opacity: 1, transform: 'none' }], { duration: 250, easing: 'ease-out' });
    } else if (el.previousElementSibling !== prev) prev ? prev.after(el) : box.prepend(el);
    prev = el;
  }
  for (const e of old.values()) e.remove();
}

function gauge(label, value, share, of = '') {
  const level = share >= GAUGE_FULL ? 'red' : share >= GAUGE_WARN ? 'orange' : 'blue';
  return `<div class="gauge"><span class="label"><span${label.startsWith('/') ? ' class="path"' : ''}>${esc(label)}</span><span>${esc(of)}</span></span><b>${esc(value)}</b>
    <div class="meter ${level}"><i style="width: ${(Math.min(1, Math.max(0, share)) * 100).toFixed(1)}%"></i></div></div>`;
}

function gauges(s) {
  const m = s.memory, used = m.total - m.available, out = [
    ['ram', gauge('RAM', `${gb(used)} used`, used / Math.max(1, m.total), gb(m.total))],
    ['swap', gauge('Swap', `${gb(m.swap_used)} used`, m.swap_used / Math.max(1, m.swap_total), gb(m.swap_total))]];
  if (s.gpu) out.push(['vram', gauge('VRAM', `${gb(s.gpu.used)} used`, s.gpu.used / Math.max(1, s.gpu.total), gb(s.gpu.total))],
    ['gpu', gauge('GPU', `${s.gpu.util} %`, s.gpu.util / 100)]);
  for (const d of s.disks) out.push(['disk ' + d.mount, gauge(d.mount === '/' ? 'SSD' : d.mount, `${gb(d.total - d.free)} used`, (d.total - d.free) / Math.max(1, d.total), gb(d.total))]);
  return out;
}

// A gauge's bar eases from its old width to its new one instead of jumping: patch swaps the element, so the old
// width is read first and played into the new one.
function drawGauges(s) {
  const box = $('#gauges'), was = new Map([...box.children].map(g => [g.dataset.key, g.querySelector('.meter i').style.width]));
  patch(box, gauges(s), false);
  if (still()) return;
  for (const g of box.children) {
    const from = was.get(g.dataset.key), bar = g.querySelector('.meter i');
    if (from && from !== bar.style.width) bar.animate([{ width: from }, { width: bar.style.width }], { duration: 300, easing: 'cubic-bezier(.16, 1, .3, 1)' });
  }
}

// The side panel: an alert per broken rule, then a row per section with its count in its state's colour.
function sidePanel(results) {
  const alerts = [];
  if (state.unreachable) alerts.push(['red', `${state.host} does not answer`]);
  if (state.snap && working(consumers(state.snap)).length > 1) alerts.push(['orange', 'Jobs run outside the one queue']);
  const ssd = state.snap?.disks.find(d => d.mount === '/');
  if (ssd && 1 - ssd.free / Math.max(1, ssd.total) >= GAUGE_FULL) alerts.push(['red', `System SSD almost full: ${gb(ssd.free)} free`]);
  patch($('#alerts'), alerts.map(([tone, text]) => [text, `<div class="alert ${tone}" role="alert">${esc(text)}</div>`]), true);
  $('#host').textContent = state.host;
  const on = $('#nav .row.on')?.dataset.key ?? SECTIONS[0].id;
  patch($('#nav'), SECTIONS.map(x => {
    const r = results[x.id];
    return [x.id, `<button class="row${x.id === on ? ' on' : ''}" type="button" ${r ? '' : 'disabled'}><span class="name">${esc(x.card ?? x.title)}</span>
      <span class="sub">${esc(r?.sub ?? 'not read')}</span><span class="fig ${r ? r.color : 'grey'}">${r ? r.count : ''}</span></button>`];
  }), false);
}

function choose(id) {
  for (const row of document.querySelectorAll('#nav .row')) row.classList.toggle('on', row.dataset.key === id);
}

function scrollToSection(id) {
  const sec = document.getElementById('s-' + id), page = $('#page');
  if (!sec) return;
  choose(id);
  spyHeld = Date.now() + SPY_HOLD_MS;
  page.scrollTo({ top: sec.offsetTop - page.offsetTop - 2, behavior: still() ? 'auto' : 'smooth' });
}

function spy() {
  if (Date.now() < spyHeld) return;
  const page = $('#page'), top = page.getBoundingClientRect().top + SPY_OFFSET, all = [...page.querySelectorAll('section[id^="s-"]')];
  let at = all.filter(sec => sec.getBoundingClientRect().top <= top).at(-1);
  // at the end of the page, the last section is the one read even when its title cannot reach the top
  if (page.scrollTop + page.clientHeight >= page.scrollHeight - 2) at = all.at(-1);
  at ??= all[0];
  if (at) choose(at.id.slice(2));
}

function header() {
  const st = $('#status'), s = state.snap;
  st.className = `status ${state.unreachable ? 'down' : s ? '' : 'reading'}`;
  const read = state.updated ? ` · read ${elapsed(Date.now() - state.updated)} ago` : '';
  st.querySelector('span').textContent = state.unreachable ? `${state.host} does not answer: ${state.unreachable.reason}${read}`
    : s ? `${s.host} up ${duration(s.now - s.boot)} · load ${(s.load[0] ?? 0).toFixed(2)} on ${s.cpus} CPUs${read}` : 'Reading the PC…';
}

const section = (id, title, note) => `<section class="panel" id="s-${id}"><div class="panel-heading"><h3>${esc(title)}</h3><span class="note">${esc(note)}</span></div><div class="rows"></div></section>`;

function draw() {
  header();
  const s = state.snap, list = s ? consumers(s) : [], results = {};
  const items = [];
  if (state.unreachable) items.push(['down', `<section class="panel down"><div class="panel-heading"><h3 class="red">The PC does not answer</h3></div>
    <code class="why">${esc(state.unreachable.reason)}</code>${state.unreachable.pc.map(l => `<p>${esc(l)}</p>`).join('')}</section>`]);
  if (s) items.push(['gauges', '<div id="gauges" class="gauges"></div>']);
  for (const x of SECTIONS) {
    if (!s && !x.always) continue;
    const r = results[x.id] = x.make(s, list);
    items.push([x.id, section(x.id, x.title, '')]);
  }
  if (!s && !state.unreachable) items.unshift(['loading', '<section class="loading"><div class="block"></div><div class="block"></div><div class="block tall"></div></section>']);
  patch($('#page'), items, true);
  if (s) drawGauges(s);
  for (const x of SECTIONS) {
    const sec = document.getElementById('s-' + x.id);
    if (!sec || !results[x.id]) continue;
    sec.querySelector('.note').textContent = results[x.id].note;
    patch(sec.querySelector('.rows'), results[x.id].rows, true);
  }
  sidePanel(results);
  spy();
}

// Readings of each download, oldest first, kept over three rate windows: aria2 saves its progress about once a
// minute, so a speed needs a reading at least RATE_WINDOW_S old.
function measureDownloads(s) {
  const next = {};
  state.rates = {};
  for (const d of s.downloads) {
    const seen = (state.readings[d.name] ?? []).filter(x => s.now - x.at <= RATE_WINDOW_S * 3);
    seen.push({ at: s.now, d });
    next[d.name] = seen;
    const oldest = seen[0];
    if (s.now - oldest.at >= RATE_WINDOW_S) {
      const r = rate(oldest.d, oldest.at, d, s.now);
      if (r) state.rates[d.name] = r;
    }
  }
  state.readings = next;
}

async function refresh() {
  if (state.loading) return;
  state.loading = true;
  $('#refresh').classList.add('spin');
  try {
    const r = await invoke('read_pc');
    state.host = r.host ?? state.host;
    if (r.pc) { state.snap = r.pc; state.unreachable = null; measureDownloads(r.pc); }
    else state.unreachable = r.unreachable ?? { reason: 'no answer', pc: [] };
    state.mac = macProcesses(r.ps ?? '', r.marker ?? 'pcmonitor');
    state.ideas = parseIdeas(r.ideas);
  } catch (e) {
    state.unreachable = { reason: String(e), pc: [] };
  }
  state.updated = Date.now();
  state.loading = false;
  $('#refresh').classList.remove('spin');
  draw();
}

$('#refresh').addEventListener('click', refresh);
$('#nav').addEventListener('click', e => { const row = e.target.closest('.row'); if (row && !row.disabled) scrollToSection(row.dataset.key); });
addEventListener('keydown', e => {
  if (e.metaKey && e.key === 'r') { e.preventDefault(); refresh(); return; }
  if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
  const rows = [...document.querySelectorAll('#nav .row:not(:disabled)')], i = rows.findIndex(r => r.classList.contains('on'));
  const next = rows[Math.min(rows.length - 1, Math.max(0, i + (e.key === 'ArrowDown' ? 1 : -1)))];
  if (next) { e.preventDefault(); scrollToSection(next.dataset.key); }
});
$('#page').addEventListener('scroll', spy, { passive: true });
setInterval(refresh, REFRESH_MS);
setInterval(header, TICK_MS);
draw();
refresh();

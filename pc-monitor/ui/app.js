// Reads the PC every 10 s through the Rust side's read_pc, then draws the side bar's queue, the gauges and the chosen
// tab or queue item from it.
const REFRESH_MS = 10000;
const TICK_MS = 1000;
// How long a failed reorder, move or delete stays as an alert over the queue.
const REORDER_ALERT_MS = 8000;
// A row's delete button deletes on a second click within this time.
const ASK_POP_MS = 100;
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
const HISTORY_SHOWN = 40;
// The colours of a split bar's parts, in order of size.
const PARTS = ['#4c8dff', '#34d399', '#fbbf24', '#c084fc', '#f472b6', '#22d3ee', '#fb923c', '#a3e635'];
const FILL = { green: '#88cb9e', yellow: '#e3be3b', orange: '#e28e4f', red: '#e2828a', blue: '#86b3de', grey: '#afb2b7', slate: '#a4b3c7', teal: '#7fc9c0', violet: '#b9a7e0' };

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const $ = s => document.querySelector(s);
const esc = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

const state = { view: { tab: 'models' }, auto: true, ideas: [], snap: null, unreachable: null, mac: [], host: 'mr-pc', updated: null, loading: false, readings: {}, rates: {} };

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

// ---- Tabs: each returns its trailing note, its rows (keyed), and its tab's count and colour.

// RAM and VRAM a thing holds now, for a row's right side.
const holds = c => !c ? '' : [c.ram >= MEMORY_SHOWN && `${gb(c.ram)} RAM`, c.vram >= MEMORY_SHOWN && `${gb(c.vram)} VRAM`].filter(Boolean).join(' · ');
const serverName = svc => [svc.alias ?? svc.unit, svc.ports.map(x => ':' + x).join(' ')].filter(Boolean).join(' ');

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
      const r = s.rotation, st = passiveState(r, s.now);
      return ['svc ' + svc.unit, row({ pill: [st.word, st.tone], name: 'Idle rotation', detail: `task ${r.task ?? '?'} of ${r.tasks}`,
        lines: [`runs the passive tasks, one hour each, while nothing else wants the PC: ${st.text}`] })];
    }
    if (svc.unit === 'ollama') {
      const loaded = s.ollama ?? [];
      return ['svc ' + svc.unit, row({ pill: s.ollama == null ? ['Not answering', 'red'] : loaded.length ? ['Loaded', 'blue'] : ['Asleep', 'grey'], name: 'ollama :11434',
        detail: since(svc.since, s.now), lines: [loaded.length ? loaded.map(m => `${m.name} · ${gb(m.size)}, ${gb(m.vram)} on the GPU`).join(', ') : 'no model loaded'] })];
    }
    const c = list.find(x => x.id === svc.unit), [p, what] = serverState(svc, c, s), lines = [[what, holds(c)].filter(Boolean).join(' · ')];
    if (svc.models.length) lines.push(`${svc.models.map(m => m.name).join(' + ')} · ${gb(sum(svc.models.map(m => m.size ?? 0)))}`);
    if (svc.speed?.decode) lines.push(`last answer ${svc.speed.decode.toFixed(1)} tok/s at ${clock(svc.speed.at, s.now)}`);
    if (MODEL_WHY[svc.alias]) lines.push(`why: ${MODEL_WHY[svc.alias][0]}`);
    if (svc.restarts > 0) lines.push(`restarted ${svc.restarts} times since boot`);
    return ['svc ' + svc.unit, row({ pill: p, name: svc.models.length ? serverName(svc) : svc.unit, detail: since(svc.since, s.now), lines })];
  });
  const left = room(s, list);
  rows.unshift(['room', left > 0
    ? `<p class="lead green">Room for one more model of up to ${gb(left)} beside what is loaded and running now</p>`
    : `<p class="lead orange">No room for another model: what is loaded and running needs ${gb(-left)} more than the PC has</p>`]);
  const hurt = s.services.some(x => x.active === 'failed');
  return { note: `RAM + VRAM ${gb(capacity(s))}, ${gb(SYSTEM_RESERVE)} kept for the system`, rows, count: s.services.length, color: hurt ? 'red' : 'green' };
}

const HOUR_ENDS = { done: ['Done', 'green'], early: ['Ended early', 'orange'], yielded: ['Gave way', 'grey'] };
// The History tab covers HISTORY_DAYS in probe.py; it turns red only for a job that failed this recently.
const HISTORY_NOTE = 'last 30 days';
const FAILED_RED_S = 86400;

function testsSection(s) {
  const done = [...s.history].sort((a, b) => b.end - a.end), mine = done.filter(p => !systemStep(p.unit)), steps = done.length - mine.length;
  const hours = [...(s.rotation?.hours ?? [])].sort((a, b) => b.end - a.end), titles = new Map((s.rotation?.list ?? []).map(t => [t.name, t.title]));
  const rows = [['h-passive', '<h4 class="sub-head">Passive tasks</h4>']];
  rows.push(...hours.map(h => [`hour ${h.task} ${h.start}`, row({ pill: HOUR_ENDS[h.result], name: titles.get(h.task) ?? h.task,
    detail: `${clock(h.start, s.now)} to ${clock(h.end, s.now)} · ${duration(h.end - h.start)}`,
    lines: [h.result === 'yielded' && `gave way to ${h.why}`, h.verdict?.text && `review: ${h.verdict.text}`] })]));
  if (!hours.length) rows.push(['none-p', `<p class="empty">No passive hour in the ${HISTORY_NOTE}</p>`]);
  rows.push(['h-jobs', '<h4 class="sub-head">Jobs from the queue</h4>']);
  rows.push(...mine.slice(0, HISTORY_SHOWN).map(p => [`run ${p.unit} ${p.start}`, row({ pill: p.failed ? ['Failed', 'red'] : ['Done', 'green'],
    name: p.unit, detail: `${clock(p.start, s.now)} to ${clock(p.end, s.now)} · ${duration(p.end - p.start)}`,
    lines: [p.count > 1 && `${p.count} runs${p.failed ? `, ${p.failed} failed` : ''}`, !p.description.startsWith('/') && p.description,
      p.log?.lines.at(-1) ? `last log line: ${p.log.lines.at(-1)}` : p.result !== 'ok' && `ended with ${p.result}`] })]));
  if (!mine.length) rows.push(['none', `<p class="empty">No job finished in the ${HISTORY_NOTE}</p>`]);
  const more = mine.length - HISTORY_SHOWN;
  const tail = [more > 0 && `${more} older ${more > 1 ? 'jobs' : 'job'}`, steps && `${steps} system ${steps > 1 ? 'steps' : 'step'} (NixOS rebuilds, agents' quick checks)`].filter(Boolean);
  if (tail.length) rows.push(['more', `<p class="empty small">Not shown: ${esc(tail.join(', '))}</p>`]);
  const failed = mine.filter(p => p.failed && s.now - p.end < FAILED_RED_S).length;
  return { note: HISTORY_NOTE, rows, count: mine.length + hours.length, color: failed ? 'red' : mine.length + hours.length ? 'green' : 'grey' };
}

function macSection(mac) {
  const rows = mac.map(m => ['mac ' + m.pid, row({ name: m.what, detail: `pid ${m.pid} · for ${m.elapsed}` })]);
  if (!rows.length) rows.push(['none', '<p class="empty">No tunnel or job on this Mac talks to the PC</p>']);
  return { note: '', rows, count: mac.length, color: mac.length ? 'blue' : 'grey', sub: mac.length ? 'tunnels and jobs to the PC' : 'nothing' };
}

const TABS = [
  { id: 'models', title: 'Models', make: (s, l) => serversSection(s, l) },
  { id: 'tests', title: 'History', make: s => testsSection(s) },
  { id: 'memory', title: 'Memory', make: (s, l) => memorySection(s, l) },
  { id: 'disks', title: 'Disks', make: s => diskSection(s) },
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

// The side panel: an alert per broken rule, then the queue (what runs, what is queued) and the passive tasks after it.
function sidePanel(s, list) {
  const alerts = [];
  if (state.unreachable) alerts.push(['red', `${state.host} does not answer`]);
  if (s && working(list).length > 1) alerts.push(['orange', 'Jobs run outside the one queue']);
  const ssd = s?.disks.find(d => d.mount === '/');
  if (ssd && 1 - ssd.free / Math.max(1, ssd.total) >= GAUGE_FULL) alerts.push(['red', `System SSD almost full: ${gb(ssd.free)} free`]);
  if (state.reorderError && Date.now() - state.reorderError.at < REORDER_ALERT_MS) alerts.push(['red', `${state.reorderError.what}: ${state.reorderError.why}`]);
  patch($('#alerts'), alerts.map(([tone, text]) => [text, `<div class="alert ${tone}" role="alert">${esc(text)}</div>`]), true);
  const on = state.view.item, blocks = {
    queue: [s ? queueItems(s, list) : [], s ? 'Empty: the PC is free for the passive tasks' : 'Not read'],
    passive: [s ? passiveItems(s) : [], s ? 'No idle rotation on the PC' : 'Not read'],
    ideas: [ideaItems(state.ideas), 'No idea waiting'],
  };
  for (const [id, [shown, empty]] of Object.entries(blocks)) {
    const items = withPending(id, shown);
    $('#n-' + id).textContent = items.length || '';
    // a row held by a drag stays as it is until it is let go
    if (state.holding?.includes(id)) continue;
    const rows = [], waiting = items.filter(x => x.drag), lead = id === 'passive' && waiting.length ? items.find(x => !x.drag) : null;
    for (const x of items) {
      if (x === lead) continue;
      if (!x.drag) rows.push([x.key, navRow(x, x.key === on)]);
      else if (x === waiting[0]) rows.push(['rank', rankGroup(waiting, on, lead)]);
    }
    patch($('#' + id), rows.length ? rows : [['none', `<p class="nav-empty">${esc(empty)}</p>`]], true);
  }
}

// A row just moved or deleted, while the PC has not been read since: gone from its list, in its new place in the
// other one, the order there the one sent.
function withPending(id, items) {
  const p = state.pending;
  if (!p || (id !== p.from && id !== p.to)) return items;
  let out = id === p.from ? items.filter(x => !(x.drag && x.unit === p.unit)) : items;
  if (id === p.to && !out.some(x => x.unit === p.item.unit)) {
    const drag = [...out.filter(x => x.drag), p.item], at = out.findIndex(x => x.drag);
    drag.sort((a, b) => (p.names.indexOf(a.unit) + 1 || Infinity) - (p.names.indexOf(b.unit) + 1 || Infinity));
    const rest = out.filter(x => !x.drag);
    out = at < 0 ? [...rest, ...drag] : [...rest.slice(0, at), ...drag, ...rest.slice(at)];
  }
  return out;
}

// With nothing chosen by hand, the page shows what runs: the queue's first job, else the passive task at work.
function autoView(s, list) {
  const first = s && (queueItems(s, list).find(x => x.live) ?? passiveItems(s).find(x => x.live));
  return first ? { item: first.key } : { tab: s ? 'models' : 'mac' };
}

function tabBar(results) {
  const on = state.view.tab;
  patch($('#tabs'), TABS.map((t, i) => {
    const r = results[t.id];
    return [t.id, `<button class="tab${t.id === on ? ' on' : ''}" type="button" role="tab" aria-selected="${t.id === on}" title="⌘${i + 1}" ${r ? '' : 'disabled'}>${esc(t.title)}${r && r.count !== '' ? `<span class="${r.color}">${esc(r.count)}</span>` : ''}</button>`];
  }), false);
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
  for (const t of TABS) if (s || t.always) results[t.id] = t.make(s, list);
  if (state.auto || (state.view.item && !itemDetail(s, list, state.view.item))) state.view = autoView(s, list);
  if (state.view.tab && !results[state.view.tab]) state.view = { tab: 'mac' };
  const items = [];
  if (state.unreachable) items.push(['down', `<section class="panel down"><div class="panel-heading"><h3 class="red">The PC does not answer</h3></div>
    <code class="why">${esc(state.unreachable.reason)}</code>${state.unreachable.pc.map(l => `<p>${esc(l)}</p>`).join('')}</section>`]);
  if (!s && !state.unreachable) items.push(['loading', '<section class="loading"><div class="block"></div><div class="block"></div><div class="block tall"></div></section>']);
  else if (state.view.item) items.push(['item ' + state.view.item, itemDetail(s, list, state.view.item)]);
  else {
    const t = TABS.find(x => x.id === state.view.tab);
    items.push(['tab ' + t.id, section(t.id, t.title, '')]);
  }
  $('#gauges').hidden = !s;
  if (s) drawGauges(s);
  patch($('#page'), items, true);
  const tab = state.view.tab && document.getElementById('s-' + state.view.tab);
  if (tab) {
    tab.querySelector('.note').textContent = results[state.view.tab].note;
    patch(tab.querySelector('.rows'), results[state.view.tab].rows, true);
  }
  tabBar(results);
  sidePanel(s, list);
}

function show(view) {
  state.view = view;
  state.auto = false;
  $('#page').scrollTop = 0;
  draw();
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
  const asked = Date.now();
  try {
    const r = await invoke('read_pc');
    state.host = r.host ?? state.host;
    if (r.pc) { state.snap = r.pc; state.unreachable = null; measureDownloads(r.pc); }
    else state.unreachable = r.unreachable ?? { reason: 'no answer', pc: [] };
    if (r.pc && state.reorderedAt && asked >= state.reorderedAt) state.dragged = state.draggedTasks = state.pending = state.reorderedAt = null;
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
for (const box of ['#queue', '#passive', '#ideas']) $(box).addEventListener('click', e => { const row = e.target.closest('.row'); if (row) show({ item: row.dataset.key }); });
// A row dragged to another place, moved to the other list or deleted: drawn so at once, then sent to the PC; a
// reading taken after the PC answered replaces what was drawn. `undo()` puts the drawing back if the PC refuses.
async function sendToPc(command, args, what, undo) {
  try {
    const r = await invoke(command, args);
    if (!r.ok) throw new Error(r.error || 'the PC did not answer');
    state.reorderedAt = Date.now();
    state.reorderError = null;
  } catch (e) {
    undo();
    state.reorderError = { at: Date.now(), what, why: String(e?.message ?? e) };
    draw();
    return;
  }
  refresh();
}

// Each list's drag order drawn meanwhile (`key`), the order read (`shown()`) and the PC command that sets it. The PC
// names a row of Priority by its unit, one of Passive by its task, or job:<unit> for a job moved there.
const LISTS = {
  queue: { key: 'dragged', shown: () => (state.snap?.jobs ?? []).filter(j => j.place).sort((a, b) => a.place - b.place).map(j => j.unit), command: 'reorder_queue' },
  passive: { key: 'draggedTasks', shown: () => passiveOrder(state.snap?.rotation).slice(1).map(t => t.name), command: 'reorder_passive' },
};
const TASK_JOB = 'idle-task-';
const rowsOf = id => !state.snap ? [] : id === 'queue' ? queueItems(state.snap, consumers(state.snap)) : passiveItems(state.snap);

rankDrag([$('#queue'), $('#passive')], {
  reorder(root, names, name, off) {
    const l = LISTS[root.id], moved = names.join() !== (state[l.key] ?? l.shown()).join();
    if (moved) state[l.key] = names;
    draw();
    settle(root, name, off);
    if (moved) sendToPc(l.command, { names }, 'Not reordered', () => { state[l.key] = null; });
  },
  // into Priority, a task runs as job idle-task-<task> and a job moved to Passive comes back; into Passive, a job
  // waits for the rotation as job:<unit>, and a task's job not yet started gives the task its place back
  move(from, to, name, at) {
    const item = rowsOf(from.id).find(x => x.drag && x.unit === name);
    if (!item) return;
    const toQueue = to.id === 'queue', task = state.snap?.jobs.find(j => j.unit === name)?.task;
    const unit = toQueue ? (name.startsWith('job:') ? name.slice(4) : TASK_JOB + name) : task ?? 'job:' + name;
    const l = LISTS[to.id], names = (state[l.key] ?? l.shown()).filter(n => n !== unit);
    names.splice(at, 0, unit);
    state.pending = { from: from.id, unit: name, to: to.id, names, item: { ...item, unit, remove: toQueue ? 'job:' + unit : unit, ord: !toQueue && !unit.startsWith('job:') ? unit.slice(0, 2) : '' } };
    draw();
    const undo = () => { state.pending = null; };
    if (toQueue) sendToPc('move_to_priority', { name, names }, 'Not moved', undo);
    else sendToPc('move_to_passive', { unit: name, names }, 'Not moved', undo);
  },
});
// A right click on a row asks before it takes it out (the templates' pill-remove-confirm, Keep or Delete).
const ask = $('#ask');
const askClose = () => {
  if (ask.hidden) return;
  const turn = ask.turn = (ask.turn ?? 0) + 1; // a reopening during the fade keeps it shown
  ask.animate({ opacity: [1, 0], scale: [1, 0.95] }, { duration: still() ? 0 : ASK_POP_MS, easing: 'ease-out', fill: 'forwards' })
    .finished.then(a => { if (ask.turn === turn) ask.hidden = true; a.cancel(); }, () => {});
};
for (const box of ['#queue', '#passive']) $(box).addEventListener('contextmenu', e => {
  const row = e.target.closest('.rank .item[data-remove]');
  if (!row) return;
  e.preventDefault();
  const name = row.dataset.remove, unit = row.dataset.unit;
  const label = [...row.querySelector('.name').childNodes].filter(n => !n.classList?.contains('ord')).map(n => n.textContent).join('').trim();
  ask.querySelector('p').textContent = name.startsWith('job:') ? `Cancel the waiting job ${label}?` : `Take ${label} out of the rotation? Its folder stays.`;
  ask.hidden = false;
  ask.turn = (ask.turn ?? 0) + 1;
  ask.getAnimations().forEach(a => a.cancel());
  const r = row.getBoundingClientRect(), h = ask.offsetHeight, below = r.bottom + 4 + h <= innerHeight;
  ask.style.left = Math.min(r.left, innerWidth - ask.offsetWidth - 8) + 'px';
  ask.style.top = (below ? r.bottom + 4 : r.top - 4 - h) + 'px';
  ask.style.transformOrigin = below ? 'top left' : 'bottom left';
  if (!still()) ask.animate({ opacity: [0, 1], scale: [0.95, 1], translate: [below ? '0 -8px' : '0 8px', '0 0'] }, { duration: ASK_POP_MS, easing: 'ease-out' });
  ask.querySelector('.keep').onclick = askClose;
  ask.querySelector('.drop').onclick = () => {
    askClose();
    state.pending = { from: box.slice(1), unit };
    draw();
    sendToPc('remove_row', { name }, 'Not deleted', () => { state.pending = null; });
  };
  ask.querySelector('.keep').focus();
});
document.addEventListener('pointerdown', e => { if (!ask.hidden && !ask.contains(e.target)) askClose(); });
document.addEventListener('keydown', e => { if (e.key === 'Escape') askClose(); });
const settings = open => { $('#settings').hidden = !open; $('#gear').setAttribute('aria-expanded', open); };
$('#gear').addEventListener('click', () => settings($('#settings').hidden));
document.addEventListener('pointerdown', e => { if (!e.target.closest('#settings, #gear')) settings(false); });
$('#tabs').addEventListener('click', e => { const tab = e.target.closest('.tab'); if (tab && !tab.disabled) show({ tab: tab.dataset.key }); });
addEventListener('keydown', e => {
  if (e.key === 'Escape' && !$('#settings').hidden) { settings(false); return; }
  if (e.metaKey && e.key === 'r') { e.preventDefault(); refresh(); return; }
  const n = Number(e.key);
  if (e.metaKey && n >= 1 && n <= TABS.length) {
    const tab = $(`#tabs .tab[data-key="${TABS[n - 1].id}"]`);
    if (tab && !tab.disabled) { e.preventDefault(); show({ tab: tab.dataset.key }); }
    return;
  }
  if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
  const rows = [...document.querySelectorAll('.blocks .row')], i = rows.findIndex(r => r.classList.contains('on'));
  const next = rows[i < 0 ? 0 : Math.min(rows.length - 1, Math.max(0, i + (e.key === 'ArrowDown' ? 1 : -1)))];
  if (next) { e.preventDefault(); show({ item: next.dataset.key }); next.scrollIntoView({ block: 'nearest' }); }
});
setInterval(refresh, REFRESH_MS);
setInterval(header, TICK_MS);
draw();
refresh();

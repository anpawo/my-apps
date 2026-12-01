// Reads the PC every 10 s through the Rust side's read_pc, then draws the side bar's queue, the gauges and, under
// them, the column (models, then the history) or the chosen item's page.
const REFRESH_MS = 10000;
const TICK_MS = 1000;
// How long a failed reorder, move or delete stays as an alert over the queue.
const REORDER_ALERT_MS = 8000;
// A row's delete button deletes on a second click within this time.
const ASK_POP_MS = 100;
// The length setter's presets in minutes, and the longest length it sends (a day).
const LEN_PRESETS = [30, 60, 120, 240];
const LEN_MAX = 1440;
// Share of a gauge above which it turns orange, then red.
const GAUGE_WARN = .75, GAUGE_FULL = .9;
// A server, job or process holding less RAM or VRAM than this shows none.
const MEMORY_SHOWN = 256 * 1048576;
// Finished jobs listed before the rest is counted in one line.
const HISTORY_SHOWN = 40;
const FILL = { green: '#88cb9e', yellow: '#e3be3b', orange: '#e28e4f', red: '#e2828a', blue: '#86b3de', grey: '#afb2b7', slate: '#a4b3c7', teal: '#7fc9c0', violet: '#b9a7e0' };

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const $ = s => document.querySelector(s);
const esc = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

const state = { view: {}, ideas: [], snap: null, unreachable: null, host: 'mr-pc', updated: null, loading: false, readings: {}, rates: {}, details: {} };

// m:ss, then h:mm:ss past an hour (the status line's own clock).
function elapsed(ms) {
  const s = Math.max(0, Math.floor(ms / 1000)), m = Math.floor((s % 3600) / 60), rest = String(s % 60).padStart(2, '0');
  return s >= 3600 ? `${Math.floor(s / 3600)}:${String(m).padStart(2, '0')}:${rest}` : `${m}:${rest}`;
}

const pill = (word, fill) => `<span class="pill" style="--fill: ${FILL[fill]}"><span>${esc(word)}</span></span>`;

function row({ pill: p, name, detail = '', lines = [], mono = '', bar = null, key = '' }) {
  return `<div class="item"${key ? ` data-key="${esc(key)}"` : ''}>${p ? pill(...p) : '<span></span>'}<div class="what">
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
  if (left > 0) rows.unshift(['room', `<p class="lead green">Room for one more model of up to ${gb(left)} beside what is loaded and running now</p>`]);
  const hurt = s.services.some(x => x.active === 'failed');
  return { note: `RAM + VRAM ${gb(capacity(s))}, ${gb(SYSTEM_RESERVE)} kept for the system`, rows, count: s.services.length, color: hurt ? 'red' : 'green' };
}

const HOUR_ENDS = { done: ['Done', 'green'], early: ['Ended early', 'orange'], yielded: ['Gave way', 'grey'] };
const HOUR_WHY = { done: 'its hour was up', early: 'its worker stopped early' };
// The column shows HISTORY_DAYS of probe.py; the PC keeps every run on its data disk (HISTORY_DIR there).
const HISTORY_NOTE = 'last 30 days';

const span = (x, s) => `${clock(x.start, s.now)} to ${clock(x.end, s.now)} · ${duration(x.end - x.start)}`;
const hourRow = (h, s, key) => row({ key, pill: HOUR_ENDS[h.result], name: (s.rotation?.list ?? []).find(t => t.name === h.task)?.title ?? h.title ?? h.task,
  detail: span(h, s), lines: [h.result === 'yielded' && `gave way to ${h.why}`, h.verdict && `review: ${h.verdict}`] });
const runRow = (p, s, key) => row({ key, pill: p.failed ? ['Failed', 'red'] : ['Done', 'green'], name: p.unit, detail: span(p, s),
  lines: [p.count > 1 && `${p.count} runs${p.failed ? `, ${p.failed} failed` : ''}`, !p.description.startsWith('/') && p.description,
    p.log ? `last log line: ${p.log}` : p.result !== 'ok' && `ended with ${p.result}`] });
const newestFirst = xs => [...xs].sort((a, b) => b.end - a.end);
// A unit run again and again ends in -<digits>, one number per run.
const unitBase = u => u.replace(/-\d+$/, '');

// Each row opens its page, with the details the PC kept for it.
function historySection(s) {
  const done = newestFirst(s.history), mine = done.filter(p => !systemStep(p.unit)), steps = done.length - mine.length;
  const hours = newestFirst(s.rotation?.hours ?? []);
  const rows = [['h-passive', '<h4 class="sub-head">Passive tasks</h4>']];
  rows.push(...hours.map(h => [`hist ${h.id}`, hourRow(h, s)]));
  if (!hours.length) rows.push(['none-p', `<p class="empty">No passive hour in the ${HISTORY_NOTE}</p>`]);
  rows.push(['h-jobs', '<h4 class="sub-head">Jobs from the queue</h4>']);
  rows.push(...mine.slice(0, HISTORY_SHOWN).map(p => [`hist ${p.id}`, runRow(p, s)]));
  if (!mine.length) rows.push(['none', `<p class="empty">No job finished in the ${HISTORY_NOTE}</p>`]);
  const more = mine.length - HISTORY_SHOWN;
  const tail = [more > 0 && `${more} older ${more > 1 ? 'jobs' : 'job'}`, steps && `${steps} system ${steps > 1 ? 'steps' : 'step'} (NixOS rebuilds, agents' quick checks)`].filter(Boolean);
  if (tail.length) rows.push(['more', `<p class="empty small">Not shown: ${esc(tail.join(', '))}</p>`]);
  return { note: s.kept ? `${HISTORY_NOTE} · all kept in ${s.kept}` : `${HISTORY_NOTE} · the PC's data disk is not mounted: nothing kept`, rows };
}

// A task's or job's page ends on its own past: the task's hours, or the job's runs, each opening its page.
function pastPart(s, kind, id) {
  const rows = kind === 'task' ? newestFirst((s.rotation?.hours ?? []).filter(h => h.task === id)).map(h => hourRow(h, s, `hist ${h.id}`))
    : newestFirst(s.history.filter(p => unitBase(p.unit) === unitBase(id))).map(p => runRow(p, s, `hist ${p.id}`));
  return part(`History <span>${HISTORY_NOTE}</span>`, rows.length ? `<div class="rows runs">${rows.join('')}</div>` : `<p class="empty">Nothing ended in the ${HISTORY_NOTE}.</p>`, true);
}

// A history row's page: what it was, then the details kept on the PC (a review, or the job's journal lines), read
// from there the first time it opens.
function historyDetail(s, id) {
  const h = (s.rotation?.hours ?? []).find(x => x.id === id), j = !h && s.history.find(x => x.id === id);
  if (!h && !j) return null;
  if (!(id in state.details)) loadDetail(id);
  const d = state.details[id], text = d == null ? 'Reading it from the PC…' : d.ok ? d.text : `Not read: ${d.error}`;
  const when = x => `${clock(x.start, s.now)} to ${clock(x.end, s.now)} · ${duration(x.end - x.start)}`;
  const kept = part(`Details <span>${esc(s.kept ? `${s.kept}/details/${id}.txt` : '')}</span>`, `<pre class="log">${esc(text)}</pre>`, true);
  if (h) return card(HOUR_ENDS[h.result], h.title ?? h.task, when(h), h.verdict ?? '',
    [part('This hour', facts([['Task', `<code>${esc(h.task)}</code>${h.was ? ` (named <code>${esc(h.was)}</code> then)` : ''}`], ['Ended', esc(h.result === 'yielded' ? `gave way to ${h.why}` : HOUR_WHY[h.result])]])), kept]);
  return card(j.failed ? ['Failed', 'red'] : ['Done', 'green'], j.unit, when(j), j.description,
    [part('This job', facts([['Runs', num(String(j.count))], ['Failed', num(String(j.failed))], ['Last ended', esc(j.result === 'ok' ? 'ok' : `with ${j.result}`)],
      ['Last log line', esc(j.log ?? '')], j.count > 1 && ['Details of', 'its last run']])), kept]);
}

async function loadDetail(id) {
  state.details[id] = null;
  try {
    state.details[id] = await invoke('history_detail', { id });
  } catch (e) {
    state.details[id] = { ok: false, error: String(e) };
  }
  draw();
}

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
  // shareable jobs (turn --shareable) may run together; anything else at work beside another breaks the one queue
  const busy = s ? working(list) : [], shared = new Set(s?.jobs.filter(j => j.shareable).map(j => j.unit));
  if (busy.length > 1 && !busy.every(c => shared.has(c.id))) alerts.push(['orange', 'Jobs run outside the one queue']);
  const ssd = s?.disks.find(d => d.mount === '/');
  if (ssd && 1 - ssd.free / Math.max(1, ssd.total) >= GAUGE_FULL) alerts.push(['red', `System SSD almost full: ${gb(ssd.free)} free`]);
  if (state.reorderError && Date.now() - state.reorderError.at < REORDER_ALERT_MS) alerts.push(['red', `${state.reorderError.what}: ${state.reorderError.why}`]);
  patch($('#alerts'), alerts.map(([tone, text]) => [text, `<div class="alert ${tone}" role="alert">${esc(text)}</div>`]), true);
  const on = state.view.item, blocks = {
    running: [s ? runningItems(s, list) : [], 'Not read'],
    queue: [s ? queueItems(s, list) : [], s ? 'Empty: the PC is free for the passive tasks' : 'Not read'],
    passive: [s ? passiveItems(s) : [], !s ? 'Not read' : s.rotation?.list?.length ? 'No other task waiting' : 'No idle rotation on the PC'],
    ideas: [ideaItems(state.ideas), 'No idea waiting'],
  };
  for (const [id, [shown, empty]] of Object.entries(blocks)) {
    const items = withPending(id, shown);
    $('#n-' + id).textContent = items.length || '';
    // a row held by a drag stays as it is until it is let go
    if (state.holding?.includes(id)) continue;
    const rows = [], waiting = items.filter(x => x.drag);
    for (const x of items) {
      if (!x.drag) rows.push([x.key, navRow(x, x.key === on)]);
      else if (x === waiting[0]) rows.push(['rank', rankGroup(waiting, on)]);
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

// The column under the gauges, top to bottom, when no item is chosen.
const COLUMN = [
  { id: 'models', title: 'Models', make: (s, l) => serversSection(s, l) },
  { id: 'history', title: 'History', make: s => historySection(s) },
];

const detailOf = (s, list, key) => key.startsWith('hist ') ? s && historyDetail(s, key.slice(5)) : itemDetail(s, list, key);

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
  const s = state.snap, list = s ? consumers(s) : [];
  if (state.view.item && !detailOf(s, list, state.view.item)) state.view = {};
  const items = [];
  if (state.unreachable) items.push(['down', `<section class="panel down"><div class="panel-heading"><h3 class="red">The PC does not answer</h3></div>
    <code class="why">${esc(state.unreachable.reason)}</code>${state.unreachable.pc.map(l => `<p>${esc(l)}</p>`).join('')}</section>`]);
  if (!s && !state.unreachable) items.push(['loading', '<section class="loading"><div class="block"></div><div class="block"></div><div class="block tall"></div></section>']);
  else if (state.view.item) items.push(['item ' + state.view.item, detailOf(s, list, state.view.item)]);
  else if (s) items.push(...COLUMN.map(c => [c.id, section(c.id, c.title, '')]));
  $('#gauges').hidden = !s;
  if (s) drawGauges(s);
  $('#back').hidden = !state.view.item;
  $('#page').classList.toggle('cols', !!s && !state.view.item);
  patch($('#page'), items, true);
  for (const c of s && !state.view.item ? COLUMN : []) {
    const r = c.make(s, list), el = document.getElementById('s-' + c.id);
    el.querySelector('.note').textContent = r.note;
    patch(el.querySelector('.rows'), r.rows, true);
  }
  sidePanel(s, list);
}

function show(view) {
  state.view = view;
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
// A chosen row clicked again, Back or Escape gives the column back.
for (const box of ['#running', '#queue', '#passive', '#ideas']) $(box).addEventListener('click', e => {
  const chip = e.target.closest('.len');
  if (chip) { openLen(chip); return; }
  const row = e.target.closest('.row');
  if (row) show(state.view.item === row.dataset.key ? {} : { item: row.dataset.key });
});
// A history row opened from an item's page goes back to that page.
$('#page').addEventListener('click', e => { const row = e.target.closest('.rows > [data-key^="hist "]'); if (row) show({ item: row.dataset.key, from: state.view.item }); });
const back = () => show(state.view.from ? { item: state.view.from } : {});
$('#back').addEventListener('click', back);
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
    state.pending = { from: from.id, unit: name, to: to.id, names, item: { ...item, unit, remove: toQueue ? 'job:' + unit : unit } };
    draw();
    const undo = () => { state.pending = null; };
    if (toQueue) sendToPc('move_to_priority', { name, names }, 'Not moved', undo);
    else sendToPc('move_to_passive', { unit: name, names }, 'Not moved', undo);
  },
});
// A popover under a row (above it near the bottom), and its close with a fade.
function popAt(box, row) {
  box.hidden = false;
  box.turn = (box.turn ?? 0) + 1;
  box.getAnimations().forEach(a => a.cancel());
  const r = row.getBoundingClientRect(), h = box.offsetHeight, below = r.bottom + 4 + h <= innerHeight;
  box.style.left = Math.min(r.left, innerWidth - box.offsetWidth - 8) + 'px';
  box.style.top = (below ? r.bottom + 4 : r.top - 4 - h) + 'px';
  box.style.transformOrigin = below ? 'top left' : 'bottom left';
  if (!still()) box.animate({ opacity: [0, 1], scale: [0.95, 1], translate: [below ? '0 -8px' : '0 8px', '0 0'] }, { duration: ASK_POP_MS, easing: 'ease-out' });
}
function popClose(box) {
  if (box.hidden) return;
  const turn = box.turn = (box.turn ?? 0) + 1; // a reopening during the fade keeps it shown
  box.animate({ opacity: [1, 0], scale: [1, 0.95] }, { duration: still() ? 0 : ASK_POP_MS, easing: 'ease-out', fill: 'forwards' })
    .finished.then(a => { if (box.turn === turn) box.hidden = true; a.cancel(); }, () => {});
}

// A row's length chip opens the setter: a preset or any number of minutes; 0 gives the default back (an hour for a
// task, until done for a job).
const lenBox = $('#len-set'), lenInput = lenBox.querySelector('input');
const lenWord = m => m % 60 ? `${m} min` : `${m / 60} h`;
function openLen(chip) {
  const { kind, id } = chip.dataset, total = +chip.dataset.total, name = chip.closest('.row').querySelector('.name').textContent.trim();
  lenBox.querySelector('p').textContent = `Run ${name} for`;
  lenBox.querySelector('.presets').innerHTML = [...LEN_PRESETS, ...(kind === 'job' ? [0] : [])]
    .map(m => `<button class="ub outline${m === total ? ' on' : ''}" type="button" data-m="${m}">${m ? lenWord(m) : 'until done'}</button>`).join('');
  lenInput.value = total || '';
  const set = m => { popClose(lenBox); sendToPc('set_minutes', { kind, name: id, minutes: m }, 'Length not set', () => {}); };
  lenBox.querySelectorAll('.presets button').forEach(b => { b.onclick = () => set(+b.dataset.m); });
  lenBox.querySelector('form').onsubmit = e => {
    e.preventDefault();
    const m = Math.round(+lenInput.value);
    if (lenInput.value !== '' && m >= 0 && m <= LEN_MAX) set(m);
  };
  popAt(lenBox, chip.closest('.row'));
  lenInput.focus();
  lenInput.select();
}

// A right click on a row asks before it takes it out (the templates' pill-remove-confirm, Keep or Delete).
const ask = $('#ask');
const askClose = () => popClose(ask);
for (const box of ['#queue', '#passive']) $(box).addEventListener('contextmenu', e => {
  const row = e.target.closest('.rank .item[data-remove]');
  if (!row) return;
  e.preventDefault();
  const name = row.dataset.remove, unit = row.dataset.unit;
  const label = row.querySelector('.name').textContent.trim();
  ask.querySelector('p').textContent = name.startsWith('job:') ? `Cancel the waiting job ${label}?` : `Take ${label} out of the rotation? Its folder stays.`;
  popAt(ask, row);
  ask.querySelector('.keep').onclick = askClose;
  ask.querySelector('.drop').onclick = () => {
    askClose();
    state.pending = { from: box.slice(1), unit };
    draw();
    sendToPc('remove_row', { name }, 'Not deleted', () => { state.pending = null; });
  };
  ask.querySelector('.keep').focus();
});
document.addEventListener('pointerdown', e => { for (const box of [ask, lenBox]) if (!box.hidden && !box.contains(e.target)) popClose(box); });
document.addEventListener('keydown', e => { if (e.key === 'Escape') { askClose(); popClose(lenBox); } });
const settings = open => { $('#settings').hidden = !open; $('#gear').setAttribute('aria-expanded', open); };
$('#gear').addEventListener('click', () => settings($('#settings').hidden));
document.addEventListener('pointerdown', e => { if (!e.target.closest('#settings, #gear')) settings(false); });
addEventListener('keydown', e => {
  if (e.key === 'Escape' && !$('#settings').hidden) { settings(false); return; }
  if (e.metaKey && e.key === 'r') { e.preventDefault(); refresh(); return; }
  if (e.key === 'Escape' && ask.hidden && lenBox.hidden && state.view.item) { back(); return; }
  if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
  const rows = [...document.querySelectorAll('.blocks .row')], i = rows.findIndex(r => r.classList.contains('on'));
  const next = rows[i < 0 ? 0 : Math.min(rows.length - 1, Math.max(0, i + (e.key === 'ArrowDown' ? 1 : -1)))];
  if (next) { e.preventDefault(); show({ item: next.dataset.key }); next.scrollIntoView({ block: 'nearest' }); }
});
setInterval(refresh, REFRESH_MS);
setInterval(header, TICK_MS);
draw();
refresh();

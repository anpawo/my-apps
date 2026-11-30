// Reads the PC every 10 s through the Rust side's read_pc, then draws the side bar and the page from it.
const REFRESH_MS = 10000;
const TICK_MS = 1000;
// A server's peak shows apart from what it holds now only when the two differ by more than this.
const PEAK_NOTE_MARGIN = GiB;
// The side bar's chosen row follows the section whose title is within this many pixels of the page's top.
const SPY_OFFSET = 48;
// After a row is clicked the page scrolls to its section: the spy waits this long so the choice does not visit the
// sections passed on the way.
const SPY_HOLD_MS = 700;
let spyHeld = 0;
// Share of a gauge above which it turns orange, then red.
const GAUGE_WARN = .75, GAUGE_FULL = .9;
const FILL = { green: '#88cb9e', yellow: '#e3be3b', orange: '#e28e4f', red: '#e2828a', blue: '#86b3de', grey: '#afb2b7', slate: '#a4b3c7' };

const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const $ = s => document.querySelector(s);
const esc = s => String(s ?? '').replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;

const state = { snap: null, unreachable: null, mac: [], host: 'mr-pc', updated: null, loading: false, readings: {}, rates: {} };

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

const memoryText = c => !c ? '' : c.need > c.now + PEAK_NOTE_MARGIN ? `${gb(c.now)} now, ${gb(c.need)} at peak` : gb(c.now);

// ---- Sections: each returns its trailing note, its rows (keyed), and its side panel row's count, colour and line.

function jobsSection(s, list) {
  const byId = new Map(list.map(c => [c.id, c])), busy = working(list);
  const rows = [];
  if (busy.length > 1) rows.push(['warn', `<p class="lead orange">${busy.length} jobs work at the same time (one queue is the rule): ${esc(busy.map(c => c.id).join(', '))}</p>`]);
  for (const job of s.jobs) {
    const c = byId.get(job.unit), queued = c?.state === 'queued', lines = [];
    if (queued) lines.push(`waits for ${job.waits.join(', ')}`);
    lines.push(phaseText(job.phase, s));
    if (job.stops.length) lines.push(`stops ${job.stops.join(', ')} while it runs, starts them again after`);
    rows.push(['job ' + job.unit, row({ pill: queued ? ['Queued', 'grey'] : ['Running', 'green'], name: job.unit,
      detail: `${since(job.since, s.now)} · ${memoryText(c)}`, lines, mono: job.log?.lines.at(-1) ?? job.script })]);
  }
  for (const l of s.loose) {
    const name = looseName(l);
    rows.push(['loose ' + l.pid, row({ pill: ['Outside the queue', 'orange'], name, detail: `${since(l.since, s.now)} · ${memoryText(byId.get(name))}`,
      lines: [l.phase.kind === 'download' ? downloadText(l.phase.what, s) : `pid ${l.pid}, started over ssh with nohup`], mono: l.log?.lines.at(-1) })]);
  }
  for (const c of s.ssh) rows.push(['ssh ' + c.pid, row({ pill: ['Over ssh', 'blue'], name: commandName(c.args), detail: `${since(c.since, s.now)} · ${gb(c.rss)}`, mono: c.args })]);
  const count = s.jobs.length + s.loose.length + s.ssh.length;
  if (!count) rows.push(['none', '<p class="empty">Nothing queued or running</p>']);
  const color = busy.length > 1 || s.loose.length ? 'orange' : busy.length ? 'green' : 'grey';
  const queued = list.filter(c => c.state === 'queued').length;
  return { note: count ? `${busy.length} working` : '', rows, count, color,
    sub: count ? `${busy.length} working${queued ? `, ${queued} queued` : ''}` : 'nothing queued or running' };
}

const VERDICT = { tooBig: ['Too big', 'red', 0], portClash: ['Same port', 'orange', 1], fits: ['Fits', 'green', 2], exclusive: ['Never together', 'grey', 3], sequential: ['One after the other', 'grey', 4] };

function fitSection(s, list) {
  const cap = capacity(s), left = room(s, list);
  const all = pairs(list, cap).sort((a, b) => VERDICT[a.kind][2] - VERDICT[b.kind][2]);
  const rows = [['room', left > 0
    ? `<p class="lead green">Room for one more model of up to ${gb(left)} beside everything awake now at its peak</p>`
    : `<p class="lead orange">No room for another model: what is awake or running needs ${gb(-left)} more than the PC has at its peak</p>`]];
  for (const v of all) rows.push([`pair ${v.a} ${v.b}`, row({ pill: VERDICT[v.kind].slice(0, 2), name: `${v.a} + ${v.b}`, lines: [v.reason] })]);
  const bad = all.filter(v => v.kind === 'tooBig' || v.kind === 'portClash').length;
  return { note: `RAM + VRAM = ${gb(cap)}, ${gb(SYSTEM_RESERVE)} kept for the system`, rows, count: all.length,
    color: bad ? 'red' : all.length ? 'green' : 'grey', sub: bad ? `${bad} ${bad > 1 ? 'pairs' : 'pair'} would not fit` : all.length ? 'no clash' : 'no model in use' };
}

function serviceState(svc) {
  return svc.active === 'active' ? ['Up', 'green'] : svc.active === 'activating' ? ['Starting', 'orange'] : [svc.active[0].toUpperCase() + svc.active.slice(1), 'red'];
}

function serversSection(s, list) {
  const rows = s.services.map(svc => {
    if (svc.unit === 'idle-rotation' && s.rotation) {
      const r = s.rotation, busy = /busy:|yielded/.test(r.last ?? '');
      return ['svc ' + svc.unit, row({ pill: r.hold ? ['Held', 'orange'] : busy ? ['Yields', 'grey'] : serviceState(svc), name: 'Idle rotation',
        detail: since(svc.since, s.now), lines: [`task ${r.task ?? '?'} of ${r.tasks}, ${duration(r.used)} of its hour used`, r.last] })];
    }
    if (svc.unit === 'ollama') {
      const loaded = s.ollama ?? [];
      const text = s.ollama == null ? 'API not answering' : !loaded.length ? 'no model loaded'
        : loaded.map(m => `${m.name} ${gb(m.size)} (${gb(m.vram)} on GPU)`).join(', ');
      return ['svc ' + svc.unit, row({ pill: serviceState(svc), name: 'ollama :11434', detail: since(svc.since, s.now), lines: [text] })];
    }
    const c = list.find(x => x.id === svc.unit);
    let p = serviceState(svc);
    const stopper = s.jobs.find(j => j.stops.includes(svc.unit) && j.phase != null);
    if (svc.active !== 'active' && stopper) p = [`Stopped by ${stopper.unit}`, 'grey'];
    if (c?.state === 'sleeping') p = ['Asleep', 'blue']; else if (c?.state === 'loaded') p = ['Loaded', 'green'];
    const lines = [];
    if (svc.models.length) lines.push(`${svc.models.map(m => m.name).join(' + ')} · ${gb(sum(svc.models.map(m => m.size ?? 0)))} to load`);
    const users = s.clients.filter(x => svc.ports.includes(x.port)).map(x => x.peer);
    if (users.length) lines.push(`in use by ${users.join(', ')}`);
    if (svc.restarts > 0) lines.push(`restarted ${svc.restarts} times since boot`);
    const name = [svc.alias ?? svc.unit, svc.ports.map(x => ':' + x).join(' ')].filter(Boolean).join(' ');
    return ['svc ' + svc.unit, row({ pill: p, name, detail: `${svc.unit} · ${since(svc.since, s.now)} · ${gb(svc.rss + svc.gpu)}`, lines })];
  });
  const hurt = s.services.some(x => x.restarts > 0 || !['active', 'activating', 'inactive'].includes(x.active));
  const up = s.services.filter(x => x.active === 'active').length, restarted = s.services.filter(x => x.restarts > 0).length;
  return { note: '', rows, count: s.services.length, color: hurt ? 'orange' : 'green', sub: `${up} up${restarted ? `, ${restarted} restarted` : ''}` };
}

function downloadsSection(s) {
  const rows = s.downloads.map(d => ['dl ' + d.name, row({ name: d.name, lines: [downloadText(d.name, s).replace(/^\S+ \S+: ?/, '')], bar: d.done / Math.max(1, d.total ?? d.done) })]);
  if (!rows.length) rows.push(['none', '<p class="empty">No download in the model folders</p>']);
  const d = s.downloads[0];
  return { note: '', rows, count: s.downloads.length, color: s.downloads.length ? 'blue' : 'grey',
    sub: d ? (d.total ? `${(d.done / d.total * 100).toFixed(1)} % of ${gb(d.total)}` : d.name) : 'none' };
}

function historySection(s) {
  const done = [...s.history].sort((a, b) => b.end - a.end);
  const rows = done.map((p, i) => [`run ${p.unit} ${p.start}`, row({ pill: p.result === 'ok' ? ['Done', 'green'] : [p.result, 'red'], name: p.unit,
    detail: `${clock(p.start, s.now)} to ${clock(p.end, s.now)} · ${duration(p.end - p.start)}`, lines: [p.log?.lines.at(-1) && `log: ${p.log.lines.at(-1)}`], mono: p.description })]);
  if (!rows.length) rows.push(['none', '<p class="empty">No job ended in the last 24 h</p>']);
  const failed = done.filter(p => p.result !== 'ok').length;
  return { note: '', rows, count: done.length, color: failed ? 'red' : done.length ? 'green' : 'grey',
    sub: failed ? `${failed} failed` : done.length ? 'all ended well' : 'none' };
}

function macSection(mac) {
  const rows = mac.map(m => ['mac ' + m.pid, row({ name: m.what, detail: `pid ${m.pid} · for ${m.elapsed}` })]);
  if (!rows.length) rows.push(['none', '<p class="empty">Nothing on this Mac works with the PC now (no tunnel, no forever.py)</p>']);
  return { note: '', rows, count: mac.length, color: mac.length ? 'blue' : 'grey', sub: mac.length ? 'tunnels and jobs to the PC' : 'nothing' };
}

const SECTIONS = [
  { id: 'jobs', title: 'Jobs', group: 'On the PC', make: (s, l) => jobsSection(s, l) },
  { id: 'fit', title: 'Can they run at the same time?', card: 'Together', group: 'On the PC', make: (s, l) => fitSection(s, l) },
  { id: 'servers', title: 'Servers', group: 'On the PC', make: (s, l) => serversSection(s, l) },
  { id: 'downloads', title: 'Downloads', group: 'Lately', make: s => downloadsSection(s) },
  { id: 'history', title: 'Ended in the last 24 h', card: 'Ended', group: 'Lately', make: s => historySection(s) },
  { id: 'mac', title: 'This Mac', group: 'Lately', make: () => macSection(state.mac), always: true },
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
  for (const d of s.disks) out.push(['disk ' + d.mount, gauge(d.mount === '/' ? 'Disk' : d.mount, `${gb(d.total - d.free)} used`, (d.total - d.free) / Math.max(1, d.total), gb(d.total))]);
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

// The side bar's queue (what runs, what is queued, the passive tasks after them) and the page a queue item opens:
// what it is, its figures, and why it uses its model.

// What works on the PC now, for the Running block: the jobs at work, processes outside the queue, a server answering
// a client, downloads, then the passive task at work or paused. It always holds a row: the PC idle says so.
function runningItems(s, list) {
  const byId = new Map(list.map(c => [c.id, c])), out = [];
  for (const job of s.jobs) {
    const c = byId.get(job.unit);
    if (c?.state === 'queued') continue;
    out.push({ key: 'job ' + job.unit, name: job.title ?? job.unit, sub: phaseText(job.phase, s) ?? 'starting', fig: duration(s.now - (job.since ?? s.now)), tone: 'green', live: true, theme: jobTheme(job), shared: !!job?.shareable, len: jobLen(job, s.now) });
  }
  for (const l of s.loose) out.push({ key: 'loose ' + l.pid, name: looseName(l), sub: 'outside the queue', fig: duration(s.now - l.since), tone: 'orange', live: true, theme: theme(l.args) });
  for (const c of s.ssh) out.push({ key: 'ssh ' + c.pid, name: commandName(c.args), sub: 'over ssh', fig: duration(s.now - c.since), tone: 'blue', live: true, theme: theme(c.args) });
  for (const svc of s.services) {
    const users = s.clients.filter(x => svc.ports.includes(x.port)).map(x => x.peer);
    if (users.length && byId.get(svc.unit)?.state === 'loaded') out.push({ key: 'svc ' + svc.unit, name: svc.alias ?? svc.unit, sub: `answering ${users.join(', ')}`, fig: '', tone: 'blue', live: true, theme: theme('model') });
  }
  for (const d of s.downloads.filter(x => !hiddenDownload(s, x))) {
    out.push({ key: 'dl ' + d.name, name: d.name, sub: d.active === false ? 'download stopped' : 'downloading', fig: d.total ? `${Math.round(d.done / d.total * 100)}%` : '', tone: d.active === false ? 'orange' : 'blue', live: d.active !== false, theme: theme(d.name) });
  }
  const task = currentTask(s);
  if (task) out.push(task);
  if (!out.length) out.push({ key: 'idle', name: 'Nothing runs', sub: 'the PC is idle: no job, no passive task', fig: '', tone: 'grey' });
  return out;
}

// A queue item: its key, name, line under it, figure on the right and tone.
function queueItems(s, list) {
  const out = [];
  queuedInOrder(s, list).forEach((c, i, all) => {
    const fits = fitsNow(s, list, c), job = s.jobs.find(j => j.unit === c.id), tone = fits ? 'grey' : 'red', th = job ? jobTheme(job) : theme(c.id), name = job?.title ?? c.id;
    // one waiting its turn is a line of the priority list, its place said by its number
    const len = job && jobLen(job, s.now);
    if (job?.place) out.push({ key: 'job ' + c.id, name, sub: '', fig: fits ? '' : 'will not fit', tone, compact: true, theme: th, drag: true, unit: c.id, remove: 'job:' + c.id, shared: !!job?.shareable, len });
    else out.push({ key: 'job ' + c.id, name, sub: `after ${c.waits.join(', ')}${fits ? '' : ', will not fit'}`, fig: `#${i + 1}`, tone, theme: th, shared: !!job?.shareable, len });
  });
  return out;
}

// A queued job fits when the RAM free at its turn holds its peak; one that loads no model always fits.
const fitsNow = (s, list, c) => !c.usesModel || roomFor(s, list, c) >= c.need;

// The queued jobs: those waiting their turn in /srv/queue/order first, in its order (or the one just dragged while
// the PC has not been read since), then those chained by hand to another job. One moved to Passive shows there.
function queuedInOrder(s, list) {
  const place = new Map(s.jobs.filter(j => j.place).map(j => [j.unit, j.place])), passive = new Set(s.jobs.filter(j => j.passive).map(j => j.unit));
  const mine = state.dragged ? new Map(state.dragged.map((u, i) => [u, i])) : null;
  const rank = c => !place.has(c.id) ? Infinity : mine?.has(c.id) ? mine.get(c.id) : place.get(c.id);
  return list.filter(c => c.state === 'queued' && !passive.has(c.id)).map((c, i) => [rank(c), i, c]).sort((a, b) => a[0] - b[0] || a[1] - b[1]).map(x => x[2]);
}

const GRIP = '<svg class="grip" viewBox="0 0 24 24" aria-hidden="true"><circle cx="9" cy="5" r="1.6"/><circle cx="9" cy="12" r="1.6"/><circle cx="9" cy="19" r="1.6"/><circle cx="15" cy="5" r="1.6"/><circle cx="15" cy="12" r="1.6"/><circle cx="15" cy="19" r="1.6"/></svg>';

// The jobs waiting their turn as the template's priority list (rank-drag): each place's number in a block of its
// own, the job in a block with a grip on its left; a drag reorders them on the PC or moves them to the other list,
// and a right click asks before it takes one out.
function rankGroup(items, on) {
  const place = (x, n) => `<div class="place"><span class="num">${n}</span>${navRow(x, x.key === on)}</div>`;
  return `<div class="rank">${items.map((x, i) => place(x, i + 1)).join('')}</div>`;
}

// How long a row runs, its chip opening the length setter (/srv/queue/set-minutes): an idle task its minutes, an hour
// unless set, run in the rotation or as a job; a plain job until done unless given a limit, counted from its turn.
const TASK_MINUTES = 60;
function lenOf(kind, id, total, end, now) {
  const text = !total ? 'until done' : end ? `${Math.max(0, Math.floor((end - now) / 60))} of ${total} min` : `${total} min`;
  return { kind, id, total: total ?? 0, text, left: !!(total && end) };
}
const jobLen = (job, now) => job.task ? lenOf('task', job.task, job.minutes ?? TASK_MINUTES, job.until, now)
  : lenOf('job', job.unit, job.minutes, job.minutes && job.turn ? job.turn + job.minutes * 60 : null, now);

const jobTheme = job => theme(job.unit, job.script, job.description, job.about, ...job.models.map(m => m.name));

// A download a job or loose process already shows as its step.
function hiddenDownload(s, d) {
  return [...s.jobs.map(j => j.phase), ...s.loose.map(l => l.phase)].some(p => p?.kind === 'download' && p.what.replace('.part', '') === d.name);
}

// The passive task at work or paused, first of the rotation's order: it shows in Running.
function currentTask(s) {
  const r = s.rotation, t = r?.list?.length && passiveOrder(r)[0];
  if (!t) return null;
  const st = passiveState(r, s.now), mins = r.working && r.deadline;
  // the minutes left of its length say it all: no line under the name
  return { key: 'task ' + t.name, name: t.title, sub: mins ? '' : st.text, fig: mins ? '' : st.word, tone: st.tone, live: r.working, theme: theme(t.name, t.title, t.about),
    len: lenOf('task', t.name, t.minutes ?? TASK_MINUTES, mins && r.deadline, s.now) };
}

// The passive tasks waiting their hour, after the one at work.
function passiveItems(s) {
  const r = s.rotation;
  if (!r?.list?.length) return [];
  const [, ...rest] = passiveOrder(r), mine = state.draggedTasks;
  // the order just dragged, while the PC has not been read since
  if (mine) rest.sort((a, b) => (mine.indexOf(a.name) + 1 || Infinity) - (mine.indexOf(b.name) + 1 || Infinity));
  return rest.map(t => {
    // a queue job moved here waits as job:<unit>, its page the job's
    if (t.job) {
      const job = s.jobs.find(j => j.unit === t.job);
      return { key: 'job ' + t.job, name: t.title, sub: '', fig: '', tone: 'grey', compact: true, theme: theme(t.job, t.title, t.about), drag: true, unit: t.name, remove: t.name, shared: !!job?.shareable, len: job && jobLen(job, s.now) };
    }
    return { key: 'task ' + t.name, name: t.title, sub: '', fig: '', tone: 'grey', compact: true, theme: theme(t.name, t.title, t.about), drag: true, unit: t.name, remove: t.name,
      len: lenOf('task', t.name, t.minutes ?? TASK_MINUTES, null, s.now) };
  });
}

function ideaItems(ideas) {
  return ideas.map((x, i) => ({ key: `idea ${i}`, name: x.title, sub: x.why || 'no reason written', fig: x.date, tone: 'grey', theme: theme(x.title, x.why) }));
}

function navRow(x, on) {
  const l = x.len, chip = l ? `<span class="len${l.left ? ' left' : ''}" role="button" tabindex="-1" title="${l.left ? 'Minutes left of its length' : 'How long it runs'}: click to set" data-kind="${l.kind}" data-id="${esc(l.id)}" data-total="${l.total}">${esc(l.text)}</span>` : '';
  const fig = x.drag && !x.fig && !chip ? '' : `<span class="fig ${x.tone}">${chip}${x.fig ? `<span>${esc(x.fig)}</span>` : ''}</span>`;
  return `<button class="row${x.shared ? ' shared' : ''}${x.compact ? ' compact' : ''}${x.drag ? ' item' : ''}${on ? ' on' : ''}" type="button" title="${esc(x.name)}${x.shared ? ' (shareable: runs beside other jobs)' : ''}" data-key="${esc(x.key)}"${x.drag ? ` data-unit="${esc(x.unit)}"` : ''}${x.remove ? ` data-remove="${esc(x.remove)}"` : ''}>${x.drag ? GRIP : ''}<span class="name">${x.live ? `<i class="dot ${x.tone}"></i>` : ''}${esc(x.name)}</span>
    ${fig}${x.theme ? `<span class="theme">${pill(x.theme.word, x.theme.fill)}</span>` : ''}</button>`;
}

// ---- The page of one queue item.

// Label and value pairs; a value's figures come in bold.
const facts = pairs => `<dl class="facts">${pairs.filter(p => p && p[1]).map(([k, v]) => `<dt>${esc(k)}</dt><dd>${v}</dd>`).join('')}</dl>`;
// A figure stands alone: digits inside a name (Qwen3.6-35B, 8k) stay plain.
const num = s => esc(s).replace(/(?<![\w.\/-])(\d+(?:[.,:/]\d+)*(?:\s?(?:GB|MB|tok\/s|min|h|s|%))?)(?![\w.\/-]?\w)/g, '<b>$1</b>');

// A block per model, and one more for why it was chosen.
function modelBlocks(s, list, models) {
  return models.flatMap(name => {
    const svc = serverOf(s, name), c = svc && list.find(x => x.id === svc.unit), why = MODEL_WHY[svc?.alias ?? name];
    const file = svc?.models[0], sp = svc?.speed;
    const state = !svc ? 'not served by a unit: the script starts it' : svc.active !== 'active' ? 'its server is stopped'
      : c?.state === 'loaded' ? `loaded, holds ${holds(c) || 'little'}` : 'asleep: loads on the first request';
    const model = `<div class="model"><div class="top"><b>${esc(svc?.alias ?? name)}</b><span class="where">${esc(svc ? `${svc.unit} ${svc.ports.map(p => ':' + p).join(' ')}` : '')}</span></div>
      ${facts([['File', file ? num(`${file.name} · ${gb(file.size ?? 0)}`) : ''], ['Now', num(state)],
        ['Last answer', sp?.decode ? num(`${sp.decode.toFixed(1)} tok/s decode, ${sp.prefill?.toFixed(0) ?? '?'} tok/s prompt, at ${clock(sp.at, s.now)}`) : '']])}</div>`;
    return [part('Model', model), why && part('Why this model', `<ul class="why-list">${why.map(w => `<li>${num(w)}</li>`).join('')}</ul>`)];
  });
}

function logBlock(log) {
  return log?.lines?.length && part(`Log <span>${esc(log.path ?? '')}</span>`, `<pre class="log">${log.lines.map(esc).join('\n')}</pre>`, true);
}

// One block of an item's page: its title on top, then what it holds; a wide one spans the page.
const part = (title, body, wide) => `<section class="panel part${wide ? ' wide' : ''}"><h4>${title}</h4>${body}</section>`;

// An item's page: a block with its state, name and what it is, then its blocks side by side.
function card(pillArgs, title, detail, about, parts) {
  return `<div class="detail"><section class="panel part wide"><div class="panel-heading"><span class="head">${pill(...pillArgs)}<h3>${esc(title)}</h3></span><span class="note">${esc(detail)}</span></div>
    ${about ? `<p class="about">${esc(about)}</p>` : ''}</section>${parts.filter(Boolean).join('')}</div>`;
}

function jobDetail(s, list, job) {
  const c = list.find(x => x.id === job.unit), queued = c?.state === 'queued', free = queued ? roomFor(s, list, c) : null;
  const models = job.models.map(m => m.name), fit = queued && c.usesModel ? `needs ${gb(c.need)} at its peak, ${gb(free)} will be free` : '';
  const body = part('This job', facts([['Unit', esc(job.unit)], ['Script', esc(job.script ?? 'none, an inline command')], ['Now', num(job.passive ? 'moved to Passive: starts when the idle rotation reaches its place' : queued ? `queued, starts after ${job.waits.join(', ')}` : phaseText(job.phase, s) ?? 'starting')],
    ['Tag', job.shareable ? 'shareable: runs beside other shareable jobs and the idle rotation' : 'monolith: runs alone'], ['Holds', num(holds(c))], ['Peak', num(fit || (c?.usesModel ? `${gb(c.need)} (its largest model and drafter)` : 'no model, it fits anytime'))],
    ['Stops', esc(job.stops.join(', '))], ['Processes', num(String(job.processes ?? ''))]]));
  const files = part('Models its script names', models.length ? `<ul class="files">${job.models.map(m => `<li><span class="who">${esc(m.name)}</span><b>${m.size ? gb(m.size) : '?'}</b></li>`).join('')}</ul>` : '<p class="empty">None.</p>');
  return card(queued ? (fitsNow(s, list, c) ? ['Queued', 'grey'] : ['Will not fit', 'red']) : ['Runs', 'green'], job.title ?? job.unit, since(job.since, s.now), job.about ?? (job.script ? '' : 'No description: started with an inline command and no --description.'),
    [body, files, ...modelBlocks(s, list, models.filter(m => serverOf(s, m))), logBlock(job.log), pastPart(s, 'job', job.unit)]);
}

function taskDetail(s, list, name) {
  const r = s.rotation, order = passiveOrder(r), i = order.findIndex(t => t.name === name), t = order[i];
  if (!t) return null;
  const current = i === 0, st = passiveState(r, s.now), last = [...r.hours].reverse().find(h => h.task === name);
  const hour = current ? (r.working && r.deadline
    ? `${Math.round((r.used + s.now - (r.since ?? s.now)) / 60)} of 60 min used, ends ${clock(r.deadline, s.now)}`
    : `${Math.round(r.used / 60)} of 60 min used`) : `after ${i} other ${i > 1 ? 'tasks' : 'task'}: about ${i} h of free PC from now`;
  const body = part('This task', facts([
    ['Runs as', esc(t.runner === 'script' ? 'its own script (run.sh), no agent' : 'Claude Code driven by the local model (worker.sh), one session after another')],
    ['This hour', num(hour)], ['Sessions', current && t.runner === 'agent' ? num(`${r.sessions} this hour`) : ''],
    ['Review', t.review_minutes ? num(`Claude reads its results every ${t.review_minutes} min${current && r.next_review ? `, next at ${clock(r.next_review, s.now)}` : ''}`) : ''],
    ['Last hour', last ? num(`${clock(last.start, s.now)} to ${clock(last.end, s.now)} (${duration(last.end - last.start)}), ${last.result === 'yielded' ? `gave way to ${last.why}` : last.result === 'early' ? 'its worker ended early' : 'done'}`) : ''],
    ['Holds', current && r.working ? num(`${gb(r.rss)} RAM for the worker`) : '']]));
  return card(current ? [st.word, st.tone] : ['Passive', 'slate'], t.title, `task ${t.name.slice(0, 2)} of ${r.tasks}`, t.about, [body, ...modelBlocks(s, list, passiveModels(r, t)), pastPart(s, 'task', name)]);
}

function itemDetail(s, list, key) {
  const [kind, ...rest] = key.split(' '), id = rest.join(' ');
  if (kind === 'idea') {
    const x = state.ideas[Number(id)];
    return x && card(['Idea', 'slate'], x.title, x.date && `added ${x.date}`, x.why || 'No reason written beside it.',
      [part('Where', facts([['From', '<code>~/self/ai-research/pc-big-models/ideas.md</code>']]))]);
  }
  if (!s) return null;
  if (kind === 'task') return taskDetail(s, list, id);
  if (kind === 'job') { const job = s.jobs.find(j => j.unit === id); return job && jobDetail(s, list, job); }
  if (kind === 'loose') {
    const l = s.loose.find(x => String(x.pid) === id), name = l && looseName(l);
    return l && card(['Outside the queue', 'orange'], name, since(l.since, s.now), 'Started over ssh with nohup, so the one queue does not wait for it.',
      [part('This process', facts([['Command', `<code>${esc(l.args)}</code>`], ['Holds', num(holds(list.find(c => c.id === name)))], ['Pid', num(String(l.pid))]])),
        ...modelBlocks(s, list, l.models.map(m => m.name).filter(m => serverOf(s, m))), logBlock(l.log)]);
  }
  if (kind === 'ssh') {
    const c = s.ssh.find(x => String(x.pid) === id);
    return c && card(['Over ssh', 'blue'], commandName(c.args), since(c.since, s.now), '', [part('This process', facts([['Command', `<code>${esc(c.args)}</code>`], ['Holds', num(`${gb(c.rss)} RAM`)]]))]);
  }
  if (kind === 'svc') {
    const svc = s.services.find(x => x.unit === id);
    return svc && card(['Answers', 'blue'], serverName(svc), since(svc.since, s.now), '',
      [part('Clients', facts([['Clients', esc(s.clients.filter(x => svc.ports.includes(x.port)).map(x => x.peer).join(', '))]])), ...modelBlocks(s, list, [svc.alias ?? svc.models[0]?.name].filter(Boolean))]);
  }
  if (kind === 'dl') {
    const d = s.downloads.find(x => x.name === id);
    return d && card(d.active === false ? ['Stopped', 'orange'] : ['Downloading', 'blue'], d.name, '', '', [part('Progress', facts([['Progress', num(downloadText(d.name, s))]]))]);
  }
  return null;
}

// ---- The template's drag (~/self/templates/web/templates/rank-drag.html), over the lists `roots` (Priority and
// Passive), which redraws replace: a list is found at each press. A press and a move of DRAG_START_PX start it; the
// row follows the pointer and the others slide out of its way, in its own list or in the other list's block it is
// over. Let go in its list, `reorder(root, units, unit, off)` hears the new order with the row's offset from its
// place, so the redrawn row glides from there; let go over the other list, `move(from, to, unit, at)` hears the place
// it takes there.
const DRAG_START_PX = 4, DRAG_SLIDE_MS = 200, DRAG_CURVE = 'cubic-bezier(.2, .8, .2, 1)';
// A click this soon after a drop is the drop's own, not a choice of the row.
const DROP_CLICK_MS = 300;

function rankDrag(roots, { reorder, move }) {
  let held = null, dropped = 0;
  const items = root => [...root.querySelectorAll('.rank .item')];
  const blockAt = y => roots.find(r => { const b = r.closest('.block').getBoundingClientRect(); return y >= b.top && y <= b.bottom; });
  const slide = (el, shift) => {
    el.style.transition = still() ? 'none' : `transform ${DRAG_SLIDE_MS}ms ${DRAG_CURVE}, background-color 150ms`;
    el.style.transform = shift ? `translateY(${shift}px)` : '';
  };
  for (const root of roots) {
    root.addEventListener('pointerdown', e => {
      const item = e.target.closest('.rank .item');
      if (!item || e.button || e.target.closest('.len')) return; // its length chip is clicked, not dragged
      const all = items(root), i = all.indexOf(item), gap = parseFloat(getComputedStyle(item.closest('.rank')).rowGap) || 0;
      held = { root, item, all, i, y: e.clientY, to: i, dy: 0, moved: false, over: root, at: 0, pitch: item.offsetHeight + gap };
    });
    root.addEventListener('click', e => { if (performance.now() - dropped < DROP_CLICK_MS) e.stopImmediatePropagation(); }, true);
  }
  addEventListener('pointermove', e => {
    const h = held;
    if (!h) return;
    const free = e.clientY - h.y;
    if (!h.moved && Math.abs(free) < DRAG_START_PX) return;
    if (!h.moved) { h.moved = true; h.item.classList.add('held'); state.holding = roots.map(r => r.id); }
    const over = blockAt(e.clientY) ?? h.root;
    if (over !== h.over && h.over !== h.root) items(h.over).forEach(el => slide(el, 0));
    h.over = over;
    if (over === h.root) {
      const dy = Math.max(-h.i * h.pitch, Math.min((h.all.length - 1 - h.i) * h.pitch, free));
      h.dy = dy; h.to = Math.round(h.i + dy / h.pitch);
      h.item.style.transform = `translateY(${dy}px)`;
      h.all.forEach((el, j) => el !== h.item && slide(el, h.i < j && j <= h.to ? -h.pitch : h.to <= j && j < h.i ? h.pitch : 0));
      return;
    }
    // over the other list: its own closes the gap, the other opens one where the pointer is (measured on the rows'
    // places, which the slides do not move)
    h.item.style.transform = `translateY(${free}px)`;
    h.all.forEach((el, j) => el !== h.item && slide(el, j > h.i ? -h.pitch : 0));
    const there = items(over);
    h.at = there.filter(el => { const b = el.parentElement.getBoundingClientRect(); return b.top + b.height / 2 < e.clientY; }).length;
    there.forEach((el, j) => slide(el, j >= h.at ? h.pitch : 0));
  });
  const drop = () => {
    const h = held;
    held = null;
    if (!h?.moved) return;
    dropped = performance.now();
    state.holding = null;
    for (const el of [...h.all, ...(h.over !== h.root ? items(h.over) : [])]) { el.style.transition = 'none'; el.style.transform = ''; }
    h.item.classList.remove('held');
    if (h.over !== h.root) return move(h.root, h.over, h.item.dataset.unit, h.at);
    const order = h.all.filter(el => el !== h.item);
    order.splice(h.to, 0, h.item);
    reorder(h.root, order.map(el => el.dataset.unit), h.item.dataset.unit, h.to !== h.i ? h.dy - (h.to - h.i) * h.pitch : h.dy);
  };
  addEventListener('pointerup', drop);
  addEventListener('pointercancel', drop);
}

// The dropped job glides from where it was let go into its redrawn place.
function settle(root, unit, off) {
  const el = root.querySelector(`.rank .item[data-unit="${CSS.escape(unit)}"]`);
  if (el && off && !still()) el.animate([{ transform: `translateY(${off}px)` }, { transform: 'none' }], { duration: DRAG_SLIDE_MS, easing: DRAG_CURVE });
}

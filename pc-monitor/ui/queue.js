// The side bar's queue (what runs, what is queued, the passive tasks after them) and the page a queue item opens:
// what it is, its figures, and why it uses its model.

// A queue item: its key, name, line under it, figure on the right and tone.
function queueItems(s, list) {
  const byId = new Map(list.map(c => [c.id, c])), out = [];
  for (const job of s.jobs) {
    const c = byId.get(job.unit);
    if (c?.state === 'queued') continue;
    out.push({ key: 'job ' + job.unit, name: job.unit, sub: phaseText(job.phase, s) ?? 'starting', fig: duration(s.now - (job.since ?? s.now)), tone: 'green', live: true });
  }
  for (const l of s.loose) out.push({ key: 'loose ' + l.pid, name: looseName(l), sub: 'outside the queue', fig: duration(s.now - l.since), tone: 'orange', live: true });
  for (const c of s.ssh) out.push({ key: 'ssh ' + c.pid, name: commandName(c.args), sub: 'over ssh', fig: duration(s.now - c.since), tone: 'blue', live: true });
  for (const svc of s.services) {
    const users = s.clients.filter(x => svc.ports.includes(x.port)).map(x => x.peer);
    if (users.length && byId.get(svc.unit)?.state === 'loaded') out.push({ key: 'svc ' + svc.unit, name: svc.alias ?? svc.unit, sub: `answering ${users.join(', ')}`, fig: '', tone: 'blue', live: true });
  }
  for (const d of s.downloads.filter(x => !hiddenDownload(s, x))) {
    out.push({ key: 'dl ' + d.name, name: d.name, sub: d.active === false ? 'download stopped' : 'downloading', fig: d.total ? `${Math.round(d.done / d.total * 100)}%` : '', tone: d.active === false ? 'orange' : 'blue', live: d.active !== false });
  }
  list.filter(c => c.state === 'queued').forEach((c, i) => {
    const free = roomFor(s, list, c);
    out.push({ key: 'job ' + c.id, name: c.id, sub: free >= c.need ? `after ${c.waits.join(', ')}` : `after ${c.waits.join(', ')}, will not fit`, fig: `#${i + 1}`, tone: free >= c.need ? 'grey' : 'red' });
  });
  return out;
}

// A download a job or loose process already shows as its step.
function hiddenDownload(s, d) {
  return [...s.jobs.map(j => j.phase), ...s.loose.map(l => l.phase)].some(p => p?.kind === 'download' && p.what.replace('.part', '') === d.name);
}

function passiveItems(s) {
  const r = s.rotation;
  if (!r?.list?.length) return [];
  return passiveOrder(r).map((t, i) => {
    if (i) return { key: 'task ' + t.name, name: t.title, sub: '', fig: t.name.slice(0, 2), tone: 'grey', compact: true };
    const st = passiveState(r, s.now);
    return { key: 'task ' + t.name, name: t.title, sub: st.text, fig: r.working && r.deadline ? `${Math.max(0, Math.floor((r.deadline - s.now) / 60))} min` : st.word, tone: st.tone, live: r.working };
  });
}

function ideaItems(ideas) {
  return ideas.map((x, i) => ({ key: `idea ${i}`, name: x.title, sub: x.why || 'no reason written', fig: x.date, tone: 'grey' }));
}

function navRow(x, on) {
  return `<button class="row${x.compact ? ' compact' : ''}${on ? ' on' : ''}" type="button" title="${esc(x.name)}"><span class="name">${x.live ? `<i class="dot ${x.tone}"></i>` : ''}${esc(x.name)}</span>
    ${x.compact ? '' : `<span class="sub">${esc(x.sub)}</span>`}<span class="fig ${x.tone}">${esc(x.fig)}</span></button>`;
}

// ---- The page of one queue item.

// Label and value pairs; a value's figures come in bold.
const facts = pairs => `<dl class="facts">${pairs.filter(p => p && p[1]).map(([k, v]) => `<dt>${esc(k)}</dt><dd>${v}</dd>`).join('')}</dl>`;
// A figure stands alone: digits inside a name (Qwen3.6-35B, 8k) stay plain.
const num = s => esc(s).replace(/(?<![\w.\/-])(\d+(?:[.,:/]\d+)*(?:\s?(?:GB|MB|tok\/s|min|h|s|%))?)(?![\w.\/-]?\w)/g, '<b>$1</b>');

function modelBlock(s, list, models) {
  if (!models.length) return '<p class="empty">It names no local model.</p>';
  return models.map(name => {
    const svc = serverOf(s, name), c = svc && list.find(x => x.id === svc.unit), why = MODEL_WHY[svc?.alias ?? name];
    const file = svc?.models[0], sp = svc?.speed;
    const state = !svc ? 'not served by a unit: the script starts it' : svc.active !== 'active' ? 'its server is stopped'
      : c?.state === 'loaded' ? `loaded, holds ${holds(c) || 'little'}` : 'asleep: loads on the first request';
    return `<div class="model"><div class="top"><b>${esc(svc?.alias ?? name)}</b><span class="detail">${esc(svc ? `${svc.unit} ${svc.ports.map(p => ':' + p).join(' ')}` : '')}</span></div>
      ${facts([['File', file ? num(`${file.name} · ${gb(file.size ?? 0)}`) : ''], ['Now', num(state)],
        ['Last answer', sp?.decode ? num(`${sp.decode.toFixed(1)} tok/s decode, ${sp.prefill?.toFixed(0) ?? '?'} tok/s prompt, at ${clock(sp.at, s.now)}`) : '']])}
      ${why ? `<h4>Why this model</h4><ul class="why-list">${why.map(w => `<li>${num(w)}</li>`).join('')}</ul>` : ''}</div>`;
  }).join('');
}

function logBlock(log) {
  return log?.lines?.length ? `<h4>Log <span>${esc(log.path ?? '')}</span></h4><pre class="log">${log.lines.map(esc).join('\n')}</pre>` : '';
}

function card(pillArgs, title, detail, body) {
  return `<section class="panel detail"><div class="panel-heading"><span class="head">${pill(...pillArgs)}<h3>${esc(title)}</h3></span><span class="note">${esc(detail)}</span></div>${body}</section>`;
}

function jobDetail(s, list, job) {
  const c = list.find(x => x.id === job.unit), queued = c?.state === 'queued', free = queued ? roomFor(s, list, c) : null;
  const models = job.models.map(m => m.name), fit = queued ? `needs ${gb(c.need)} at its peak, ${gb(free)} will be free` : '';
  const body = facts([['Script', esc(job.script ?? job.description)], ['Now', num(queued ? `queued, starts after ${job.waits.join(', ')}` : phaseText(job.phase, s) ?? 'starting')],
    ['Holds', num(holds(c))], ['Peak', num(fit || (c?.need ? `${gb(c.need)} (its largest model and drafter)` : ''))],
    ['Stops', esc(job.stops.join(', '))], ['Processes', num(String(job.processes ?? ''))]])
    + `<h4>Models its script names</h4>` + (models.length ? `<ul class="files">${job.models.map(m => `<li><span class="who">${esc(m.name)}</span><b>${m.size ? gb(m.size) : '?'}</b></li>`).join('')}</ul>` : '<p class="empty">None.</p>')
    + modelBlock(s, list, models.filter(m => serverOf(s, m))) + logBlock(job.log);
  return card(queued ? (free >= c.need ? ['Queued', 'grey'] : ['Will not fit', 'red']) : ['Runs', 'green'], job.unit, since(job.since, s.now), body);
}

function taskDetail(s, list, name) {
  const r = s.rotation, order = passiveOrder(r), i = order.findIndex(t => t.name === name), t = order[i];
  if (!t) return null;
  const current = i === 0, st = passiveState(r, s.now), last = [...r.hours].reverse().find(h => h.task === name);
  const hour = current ? (r.working && r.deadline
    ? `${Math.round((r.used + s.now - (r.since ?? s.now)) / 60)} of 60 min used, ends ${clock(r.deadline, s.now)}`
    : `${Math.round(r.used / 60)} of 60 min used`) : `after ${i} other ${i > 1 ? 'tasks' : 'task'}: about ${i} h of free PC from now`;
  const body = `<p class="about">${esc(t.about)}</p>` + facts([
    ['Runs as', esc(t.runner === 'script' ? 'its own script (run.sh), no agent' : 'Claude Code driven by the local model (worker.sh), one session after another')],
    ['This hour', num(hour)], ['Sessions', current && t.runner === 'agent' ? num(`${r.sessions} this hour`) : ''],
    ['Review', t.review_minutes ? num(`Claude reads its results every ${t.review_minutes} min${current && r.next_review ? `, next at ${clock(r.next_review, s.now)}` : ''}`) : ''],
    ['Last hour', last ? num(`${clock(last.start, s.now)} to ${clock(last.end, s.now)} (${duration(last.end - last.start)}), ${last.result === 'yielded' ? `gave way to ${last.why}` : last.result === 'early' ? 'its worker ended early' : 'done'}`) : ''],
    ['Holds', current && r.working ? num(`${gb(r.rss)} RAM for the worker`) : '']])
    + modelBlock(s, list, passiveModels(r, t));
  return card(current ? [st.word, st.tone] : ['Passive', 'slate'], t.title, `task ${t.name.slice(0, 2)} of ${r.tasks}`, body);
}

function itemDetail(s, list, key) {
  const [kind, ...rest] = key.split(' '), id = rest.join(' ');
  if (kind === 'idea') {
    const x = state.ideas[Number(id)];
    return x && card(['Idea', 'slate'], x.title, x.date && `added ${x.date}`, `<p class="about">${esc(x.why || 'No reason written beside it.')}</p>`
      + facts([['From', '<code>~/self/ai-research/pc-big-models/ideas.md</code>']]));
  }
  if (!s) return null;
  if (kind === 'task') return taskDetail(s, list, id);
  if (kind === 'job') { const job = s.jobs.find(j => j.unit === id); return job && jobDetail(s, list, job); }
  if (kind === 'loose') {
    const l = s.loose.find(x => String(x.pid) === id), name = l && looseName(l);
    return l && card(['Outside the queue', 'orange'], name, since(l.since, s.now), facts([['Command', `<code>${esc(l.args)}</code>`],
      ['Why orange', esc('started over ssh with nohup, so the one queue does not wait for it')], ['Holds', num(holds(list.find(c => c.id === name)))], ['Pid', num(String(l.pid))]])
      + modelBlock(s, list, l.models.map(m => m.name).filter(m => serverOf(s, m))) + logBlock(l.log));
  }
  if (kind === 'ssh') {
    const c = s.ssh.find(x => String(x.pid) === id);
    return c && card(['Over ssh', 'blue'], commandName(c.args), since(c.since, s.now), facts([['Command', `<code>${esc(c.args)}</code>`], ['Holds', num(`${gb(c.rss)} RAM`)]]));
  }
  if (kind === 'svc') {
    const svc = s.services.find(x => x.unit === id);
    return svc && card(['Answers', 'blue'], serverName(svc), since(svc.since, s.now),
      facts([['Clients', esc(s.clients.filter(x => svc.ports.includes(x.port)).map(x => x.peer).join(', '))]]) + modelBlock(s, list, [svc.alias ?? svc.models[0]?.name].filter(Boolean)));
  }
  if (kind === 'dl') {
    const d = s.downloads.find(x => x.name === id);
    return d && card(d.active === false ? ['Stopped', 'orange'] : ['Downloading', 'blue'], d.name, '', facts([['Progress', num(downloadText(d.name, s))]]));
  }
  return null;
}

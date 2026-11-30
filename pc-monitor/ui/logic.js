// What the PC's reading means: who holds memory, whether two of them fit together, and the Mac's side. No DOM here.
const GiB = 1073741824;
// Memory the OS, the desktop-less NixOS services and the page cache's floor keep for themselves.
const SYSTEM_RESERVE = 2 * GiB;
// A llama-server with --sleep-idle-seconds drops its weights when idle: below this it is asleep, not loaded.
const LOADED_FLOOR = 2 * GiB;
// aria2 writes its progress file about once a minute: a speed is read over at least this long.
const RATE_WINDOW_S = 90;
// An ssh to the PC younger than this is an agent's one-off command, not something running on the PC's behalf.
const SSH_MIN_S = 60;
const PC_HOSTS = ['mr-pc', 'marius-pc', 'jarvis-pc'];
const MAC_JOBS = ['forever.py'];

const sum = xs => xs.reduce((a, b) => a + b, 0);
const max0 = xs => xs.length ? Math.max(...xs) : 0;
const base = p => p.split('/').pop();

const isDrafter = name => /assistant|draft/i.test(name);

// A job's scripts run their models one after another: its peak is the largest model, plus a drafter if it uses one.
function peakModelBytes(models) {
  const main = max0(models.filter(m => !isDrafter(m.name) && m.size != null).map(m => m.size));
  const drafter = max0(models.filter(m => isDrafter(m.name) && m.size != null).map(m => m.size));
  return main === 0 ? 0 : main + drafter;
}

// "…/venv/bin/python3 …/venv/bin/atsa run --symbols …" -> "atsa run"
function commandName(args) {
  const words = args.split(' ').filter(Boolean);
  const interpreters = new Set(['python', 'python3', 'node', 'bash', 'sh', 'uv', 'env']);
  while (words.length && (interpreters.has(base(words[0])) || words[0].startsWith('-'))) words.shift();
  if (!words.length) return args;
  const name = base(words[0]), verb = words[1];
  return verb && !verb.startsWith('-') && !verb.includes('/') ? `${name} ${verb}` : name;
}

function looseName(l) {
  if (l.phase.kind === 'download') return 'download ' + l.phase.what.replace('.part', '');
  if (l.phase.kind === 'model') return 'llama-server ' + l.phase.what;
  return commandName(l.phase.what);
}

// Something on the PC that holds or will hold memory: a model server, a queued or running job, a loose process.
// now: RAM + VRAM measured on its processes; need: what it takes at its peak.
function consumers(s) {
  const out = [];
  // A server still starting will hold its model in a moment: it counts like a running one.
  for (const svc of s.services) {
    if (!['active', 'activating', 'reloading'].includes(svc.active) || !svc.models.length) continue;
    const now = svc.rss + svc.gpu;
    out.push({ id: svc.unit, kind: 'server', state: now >= LOADED_FLOOR ? 'loaded' : 'sleeping', now, ram: svc.rss, vram: svc.gpu,
      need: Math.max(now, sum(svc.models.map(m => m.size ?? 0))), models: svc.models.map(m => m.name), ports: svc.ports,
      waits: [], stops: [], usesModel: true });
  }
  const active = new Set([...s.services.filter(x => x.active === 'active').map(x => x.unit), ...s.jobs.map(j => j.unit)]);
  for (const job of s.jobs) {
    // one waiting its turn in /srv/queue/order, or for the idle rotation, polls with short-lived commands, so its
    // phase is no sign of work
    const queued = job.place != null || job.passive || (job.phase == null && job.waits.some(w => active.has(w)));
    const now = job.rss + job.gpu;
    out.push({ id: job.unit, kind: 'job', state: queued ? 'queued' : 'working', now, ram: job.rss, vram: job.gpu, need: Math.max(now, peakModelBytes(job.models)),
      models: job.models.map(m => m.name), ports: job.ports, waits: job.waits, stops: job.stops, usesModel: job.models.length > 0 });
  }
  for (const l of s.loose) {
    // A loose download writes its model to disk; only a loose llama-server holds one in memory.
    const serving = l.phase.kind === 'model', now = l.rss + l.gpu;
    out.push({ id: looseName(l), kind: 'loose', state: 'working', now, ram: l.rss, vram: l.gpu, need: serving ? Math.max(now, peakModelBytes(l.models)) : now,
      models: serving ? l.models.map(m => m.name) : [], ports: l.ports, waits: [], stops: [], usesModel: serving });
  }
  return out;
}

// Can a and b hold their peaks at the same time? Queue order and stopped units come first: those never overlap.
// Capacity is RAM plus VRAM: llama.cpp splits a model between the two.
function verdict(a, b, capacity) {
  const together = a.need + b.need;
  const v = (kind, reason) => ({ kind, a: a.id, b: b.id, together, reason });
  if (a.waits.includes(b.id)) return v('sequential', `${a.id} waits for ${b.id} to end`);
  if (b.waits.includes(a.id)) return v('sequential', `${b.id} waits for ${a.id} to end`);
  if (b.kind === 'server' && a.stops.includes(b.id)) return v('exclusive', `${a.id} stops ${b.id} while it runs`);
  if (a.kind === 'server' && b.stops.includes(a.id)) return v('exclusive', `${b.id} stops ${a.id} while it runs`);
  const shared = a.ports.filter(p => b.ports.includes(p));
  if (shared.length) return v('portClash', `both listen on :${Math.min(...shared)}`);
  const room = capacity - SYSTEM_RESERVE;
  if (together <= room) return v('fits', `${gb(together)} of ${gb(room)} at their peaks`);
  return v('tooBig', `${gb(together)} at their peaks, ${gb(room)} available: the PC would swap`);
}

// Every pair worth judging: two consumers that hold a model, or anything beside a model holder.
function pairs(list, capacity) {
  const out = [];
  list.forEach((a, i) => list.slice(i + 1).forEach(b => { if (a.usesModel || b.usesModel) out.push(verdict(a, b, capacity)); }));
  return out;
}

const capacity = s => s.memory.total + (s.gpu?.total ?? 0);

// Memory left for one more model if everything running or awake now reached its peak. Servers a working job stops
// are left out: they are down while it holds its model.
function room(s, list) {
  const stopped = new Set(list.filter(c => c.state === 'working').flatMap(c => c.stops));
  const held = sum(list.filter(c => c.state !== 'queued' && !(c.kind === 'server' && stopped.has(c.id))).map(c => c.need));
  return capacity(s) - SYSTEM_RESERVE - held;
}

// Memory left for a queued job once it starts: what it waits for has ended, the servers it stops are down, the rest
// keeps its peak.
function roomFor(s, list, job) {
  const gone = new Set([...job.waits, ...job.stops, job.id]);
  const held = sum(list.filter(c => c.state !== 'queued' && !gone.has(c.id)).map(c => c.need));
  return capacity(s) - SYSTEM_RESERVE - held;
}

// A unit NixOS or an agent's one-off check starts, not a job of his.
const systemStep = unit => /^run-[pu]\d|^nixos-rebuild|switch-to-configuration/.test(unit);

// Jobs doing work at the same moment (queued ones aside): his rule is one at a time.
const working = list => list.filter(c => c.kind !== 'server' && c.state === 'working');

// ideas.md's list: "- DD/MM title: why" per line; a line without a date or a colon keeps what it has.
function parseIdeas(text) {
  return (text ?? '').split('\n').filter(l => /^\s*[-*] /.test(l)).map(l => {
    const m = l.replace(/^\s*[-*] /, '').replace(/`/g, '').trim().match(/^(?:(\d{1,2}\/\d{1,2})\s+)?([^:]+?)(?::\s*(.*))?$/);
    return { date: m?.[1] ?? '', title: m?.[2] ?? l, why: m?.[3] ?? '' };
  });
}

function gb(bytes) {
  const g = bytes / GiB;
  if (g < 1) return `${Math.round(bytes / 1048576)} MB`;
  return g >= 10 ? `${Math.round(g)} GB` : `${g.toFixed(1)} GB`;
}

function duration(seconds) {
  const s = Math.floor(Math.max(0, seconds)), d = Math.floor(s / 86400), h = Math.floor(s % 86400 / 3600), m = Math.floor(s % 3600 / 60);
  if (d > 0) return `${d} d ${h} h`;
  if (h > 0) return `${h} h ${String(m).padStart(2, '0')} min`;
  if (m > 0) return `${m} min`;
  return `${s} s`;
}

function clock(epoch, now) {
  if (epoch == null) return '?';
  const d = new Date(epoch * 1000), n = new Date(now * 1000), two = x => String(x).padStart(2, '0');
  const time = `${two(d.getHours())}:${two(d.getMinutes())}`;
  return d.toDateString() === n.toDateString() ? time : `${two(d.getDate())}/${two(d.getMonth() + 1)} ${time}`;
}

const since = (epoch, now) => epoch == null ? '' : `since ${clock(epoch, now)} (${duration(now - epoch)})`;

// Download speed and time left from an older reading of the same file and the current one.
function rate(previous, previousAt, current, at) {
  if (!previous || previousAt == null || at <= previousAt || current.done < previous.done) return null;
  const r = (current.done - previous.done) / (at - previousAt);
  if (r <= 0) return { perSecond: 0, left: null };
  return { perSecond: r, left: current.total != null ? (current.total - current.done) / r : null };
}

// ps's etime, [[dd-]hh:]mm:ss, in seconds.
function elapsedSeconds(etime) {
  const [days, clockPart] = etime.includes('-') ? etime.split('-') : ['0', etime];
  return Number(days) * 86400 + clockPart.split(':').map(Number).reduce((a, b) => a * 60 + b, 0);
}

// The Mac's processes that work with the PC, from `ps -axo pid=,etime=,comm=,args=`: ssh tunnels to it, ssh
// sessions older than a one-off command, and forever.py. `own` marks this app's own ssh, left out.
function macProcesses(ps, own) {
  const out = [];
  for (const line of ps.split('\n')) {
    const m = line.trim().match(/^(\d+)\s+(\S+)\s+(\S+)\s+(.*)$/);
    if (!m) continue;
    const [, pid, etime, path, args] = m, comm = base(path);
    if (args.includes(own)) continue;
    const words = args.split(' ').filter(Boolean);
    const host = words.find(w => PC_HOSTS.includes(w));
    if (comm === 'ssh' && host) {
      const forwards = words.slice(0, -1).flatMap((w, i) => ['-L', '-R'].includes(w) ? [`${w} ${words[i + 1]}`] : []);
      if (!forwards.length && elapsedSeconds(etime) < SSH_MIN_S) continue;
      out.push({ pid: Number(pid), elapsed: etime, what: forwards.length ? `ssh tunnel ${forwards.join(', ')}` : `ssh ${host}` });
    } else if (/^python/i.test(comm)) {
      const script = words.find(w => MAC_JOBS.some(j => w.endsWith(j)));
      if (script) out.push({ pid: Number(pid), elapsed: etime, what: base(script) });
    }
  }
  return out;
}

// Why each served model was picked: the measures written beside its unit in ~/self/my-setup/linux/nixos/mr-pc.nix
// (29/11, ~/self/ai-research/pc-big-models), keyed by the alias it is served under.
const MODEL_WHY = {
  'qwen3.6-35b-a3b': [
    'Mixture of experts: 3B of its 35B parameters work per token, so it decodes 32.9 tok/s at 8k on a 6 GB card',
    'The fastest that fits 32 GB RAM + 6 GB VRAM: a dense 27B decodes 3.4 tok/s, qwen3.5-9b 12.0',
    'Its MTP head drafts 2 tokens: 32.9 tok/s against 30.8 without, prefill 958 tok/s at 8k'],
  'gemma-4-26b-a4b': [
    'Scores 71/74 on the held battery against 64 for Qwen3.6: picked for fischer-entry\'s search',
    'Decodes 33.5 tok/s at 8k and 18.7 at 32k with its MTP drafter, prefill 525 tok/s',
    'Uses 5.2 GB of VRAM, so it loads only once Qwen has slept 10 min'],
  'qwen3.6-35b-a3b-heretic': [
    'Qwen3.6 with refusals removed: 10/100 refused against 83/100 for the stock model, KL 0.0015',
    'Same speed and setup as qwen3.6-35b-a3b; started by hand for work the stock model refuses'],
};

// The idle rotation runs its tasks one hour each in turn: the current one first, then the ones after it.
function passiveOrder(r) {
  const all = r?.list ?? [], i = all.findIndex(t => t.name === r.task);
  return i < 0 ? all : [...all.slice(i), ...all.slice(0, i)];
}

// The rotation waits this long with nothing else on the PC before it starts (IDLE_AFTER_S in rotation.sh).
const PASSIVE_IDLE_S = 30;

// What the rotation's current task is doing: the pill's word and tone, and a line.
function passiveState(r, now) {
  if (r.hold) return { word: 'Held', tone: 'orange', text: 'held by hand (HOLD file)' };
  if (r.working) return { word: 'Runs', tone: 'green', text: r.deadline ? `${duration(r.deadline - now)} left of its hour` : 'runs' };
  if (r.waits) return { word: 'Paused', tone: 'grey', text: `paused for ${r.waits}` };
  return { word: 'Waiting', tone: 'grey', text: `starts once the PC has been free ${PASSIVE_IDLE_S} s` };
}

// The models a passive task works with: its own script's, or the one worker.sh drives Claude Code with.
const passiveModels = (r, t) => t.runner === 'script' ? t.models : [r.worker_model].filter(Boolean);

// The server that serves a model, by its alias or its file.
const serverOf = (s, model) => s.services.find(svc => svc.alias === model || svc.models.some(m => m.name === model));

// What kind of work an item is, read off its names and brief, first match wins: the speed-up tasks (named *-opti-*)
// first, then crypto before trading, since both speak of backtests and symbols; a job without a known word is Other.
const THEMES = [
  ['Opti', 'teal', /-opti-|gateguard|mcp-launch/i],
  ['Crypto', 'yellow', /crypto|\bbtc\b|bitcoin|\beth\b|ethereum|binance/i],
  ['Trading', 'blue', /trading|fischer|\bqqq\b|\bspy\b|tqqq|ticker|intraday|backtest|momentum|\betf\b|\batsa\b|--symbols|stock/i],
  ['Models', 'violet', /model|gguf|llama|gemma|qwen|\bmtp\b|heretic|bonsai|\bptq\b|quant|drafter|tok\/s/i],
];
function theme(...texts) {
  const text = texts.filter(Boolean).join(' '), hit = THEMES.find(([, , re]) => re.test(text));
  return hit ? { word: hit[0], fill: hit[1] } : { word: 'Other', fill: 'grey' };
}

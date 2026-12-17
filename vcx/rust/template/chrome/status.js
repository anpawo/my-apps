// The status line (what the agent is doing, since when) and the loading bar over the composer.

import { $, make } from '../dom.js';
import { barPercent, progress, setPill } from './parts.js';
import { shared, shown, state } from './state.js';

const ELAPSED_TICK_MS = 1000;
const SECONDS_PER_MINUTE = 60;
const SECONDS_PER_HOUR = 3600;
const THOUSAND = 1000;
// The status pill's own fills (WT-037): violet, orange, grey and green.
const TONE_FILLS = { busy: '#b4a5e7', pending: '#e28e4f', off: '#afb2b7', ready: '#88cb9e', linked: '#b4a5e7', waiting: '#86b3de' };
// A linked session in one of these states still works (vcx-app `tasks::shown_state`, which colours the window's card).
const LINKED_WORKING = ['working', 'pending', 'fresh'];
let busySince = null;
let ticking = null;

function activity(meta) {
  if (meta.busy) return meta.status === 'Reconnecting…' ? meta.status : 'Thinking';
  if (!meta.ready) return 'Not connected';
  if (meta.needsAttention || meta.status === 'Stopped') return meta.status;
  return meta.backgroundTasks > 0 ? 'Pending action' : 'Ready';
}

// The command running now, or the last one the turn ran: the thoughts are in the chat (17/12).
function doing() {
  for (const row of window.vcx.turnRows) {
    if (row.kind !== 'activity' || !row.items.length) continue;
    const item = row.items.at(-1);
    return String(item.title || item.command || item.type || '').split('\n')[0].trim();
  }
  return '';
}

// The actions this turn has run so far, as its work block counts them.
function actionCount() {
  let count = 0;
  for (const row of window.vcx.turnRows) if (row.kind === 'activity') count += row.items.length;
  return count;
}

function elapsed() {
  if (busySince === null) return '';
  const seconds = Math.max(0, Math.floor((shared.clock() - busySince) / THOUSAND));
  const minutes = Math.floor((seconds % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE), rest = String(seconds % SECONDS_PER_MINUTE).padStart(2, '0');
  return seconds >= SECONDS_PER_HOUR ? `${Math.floor(seconds / SECONDS_PER_HOUR)}:${String(minutes).padStart(2, '0')}:${rest}` : `${minutes}:${rest}`;
}

// The bar, and its percent and time left, which end the status line right over the bar's right end.
export function loadingBar() {
  const bar = make('div'), left = make('span');
  bar.id = 'loading';
  bar.ariaHidden = 'true';
  bar.setAttribute('role', 'progressbar');
  left.id = 'status-left';
  return { bar, words: [left] };
}

function drawProgress() {
  const bar = $('loading'), on = Boolean(state.progress), { label = '', detail, fraction } = state.progress || {};
  $('status-left').textContent = detail || '';
  if (on) {
    bar.ariaLabel = label;
    progress(bar, barPercent(fraction));
    // A bar that opens starts where its work stands: without this read, it would glide there from the last one's end.
    if (!bar.classList.contains('on')) void getComputedStyle(bar).backgroundSize;
  }
  bar.classList.toggle('on', on);
  bar.ariaHidden = String(!on);
}

// A ready window whose linked sessions still work, or one of which waits on an approval, says so beside Ready.
function linkedTone(meta, tone) {
  if (tone !== 'ready' || meta.needsAttention) return { tone, more: '' };
  const sessions = state.linkedSessions || [];
  const waiting = sessions.filter(session => session.state === 'waiting').length;
  const working = sessions.filter(session => LINKED_WORKING.includes(session.state)).length;
  if (waiting) return { tone: 'waiting', more: ` · ${waiting} linked waiting on you` };
  return working ? { tone: 'linked', more: ` · ${working} linked working` } : { tone, more: '' };
}

export function drawStatus() {
  const meta = state.meta;
  const pending = !meta.busy && !meta.needsAttention && meta.backgroundTasks > 0;
  const { tone, more } = linkedTone(meta, meta.busy ? 'busy' : !meta.ready ? 'off' : pending ? 'pending' : 'ready');
  $('dot').className = tone;
  $('status').dataset.tone = tone;
  const pill = $('status-pill'), word = (activity(meta) || '') + more;
  // app.js still writes its own word on each state; ours goes back at once unless it changed, then it swaps in.
  if (shown.status && word !== shown.status) setPill(pill, word, TONE_FILLS[tone]);
  else {
    $('status-text').textContent = word;
    pill.style.setProperty('--fill', TONE_FILLS[tone]);
  }
  shown.status = word;
  const running = meta.busy ? doing() : '';
  $('status-doing').textContent = running ? `· ${running}` : '';
  $('status-elapsed').textContent = meta.busy ? `· ${elapsed()}` : '';
  drawProgress();
  const actions = meta.busy ? actionCount() : 0;
  $('status-actions').textContent = actions ? `· ${actions} ${actions === 1 ? 'action' : 'actions'}` : '';
  const requests = meta.requests || [];
  const asking = requests.length > 0 && requests[0].kind !== 'question';
  const note = asking ? 'Your answer is needed' : !meta.ready && meta.status ? meta.status : '';
  $('status-note').textContent = note;
  $('status-note').hidden = !note;
}

// The clock runs only while a turn does; hidden windows keep their timers, they only lose frames.
export function tick() {
  if (state.meta.busy && busySince === null) busySince = shared.clock();
  if (!state.meta.busy) busySince = null;
  if (state.meta.busy && !ticking) ticking = setInterval(drawStatus, ELAPSED_TICK_MS);
  if (!state.meta.busy && ticking) {
    clearInterval(ticking);
    ticking = null;
  }
}

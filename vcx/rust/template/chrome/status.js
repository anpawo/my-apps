// The status line (what the agent is doing, since when) and the loading bar over the composer.

import { $, make } from '../dom.js';
import { barPercent, progress, setPill } from './parts.js';
import { shared, shown, state } from './state.js';

const ELAPSED_TICK_MS = 1000;
const SECONDS_PER_MINUTE = 60;
const SECONDS_PER_HOUR = 3600;
const THOUSAND = 1000;
// The status pill's own fills (WT-037): violet, orange, grey and green.
const TONE_FILLS = { busy: '#b4a5e7', pending: '#e28e4f', off: '#afb2b7', ready: '#88cb9e' };
let busySince = null;
let ticking = null;

function activity(meta) {
  if (meta.busy) return meta.status === 'Reconnecting…' ? meta.status : 'Thinking';
  if (!meta.ready) return 'Not connected';
  if (meta.needsAttention || meta.status === 'Stopped') return meta.status;
  return meta.backgroundTasks > 0 ? 'Pending action' : 'Ready';
}

function firstLine(html) {
  const parsed = document.createElement('template');
  parsed.innerHTML = html;
  const block = [...parsed.content.children].find(node => node.textContent.trim());
  return block ? block.textContent.trim().split('\n')[0].trim() : '';
}

function doing() {
  for (const row of window.vcx.turnRows) {
    if (row.kind !== 'assistant') continue;
    if (row.items.some(item => item.finalAnswer)) return '';
    const line = firstLine(row.items.map(item => item.html || '').join(''));
    if (line) return line;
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

// The words twice, one over the other: gray on the track, and white on the fill, which is cut where the work stands.
export function loadingBar() {
  const node = make('div'), track = make('div', 'track'), fill = make('span', 'fill');
  node.id = 'loading';
  node.ariaHidden = 'true';
  track.setAttribute('role', 'progressbar');
  fill.ariaHidden = 'true';
  track.append(make('span', 'words'), fill);
  node.append(track);
  return node;
}

function drawProgress() {
  const node = $('loading'), track = node.firstElementChild, on = Boolean(state.progress);
  if (on) {
    const { label, detail, fraction } = state.progress;
    for (const layer of track.children) layer.replaceChildren(make('span', 'waited', label), make('span', '', detail ? ` · ${detail}` : ''));
    track.ariaLabel = label;
    progress(track, barPercent(fraction));
    // A bar that opens starts where its work stands: without this read, it would glide there from the last one's end.
    if (!node.classList.contains('on')) void track.lastElementChild.offsetWidth;
  }
  node.classList.toggle('on', on);
  node.ariaHidden = String(!on);
}

export function drawStatus() {
  const meta = state.meta;
  const pending = !meta.busy && !meta.needsAttention && meta.backgroundTasks > 0;
  const tone = meta.busy ? 'busy' : !meta.ready ? 'off' : pending ? 'pending' : 'ready';
  $('dot').className = tone;
  $('status').dataset.tone = tone;
  const pill = $('status-pill'), word = activity(meta) || '';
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

// The window around the transcript and the composer: the status line, the status bar
// and its popovers, the permission prompt, the task bar, notices and the title. It reads the messages app.js reads.
// Each element is one of his web templates (~/self/templates/web), named where its effect is copied.

import { $, make } from './dom.js';
import { post } from './chrome/parts.js';
import { cardBar } from './chrome/widgets.js';
import { drawStatus, loadingBar, tick } from './chrome/status.js';
import { askDebateQuota } from './chrome/debate.js';
import { drawBar, showAgents, showUpdateWords } from './chrome/bar.js';
import { drawPermission } from './chrome/permission.js';
import { close, drawPopover } from './chrome/popovers.js';
import { drawTasks } from './chrome/tasks.js';
import { flowing } from './chrome/column-flow.js';
import { drawSession, sessionPanel } from './chrome/capabilities.js';
import { drawMachine, machinePanel } from './chrome/machine-panel.js';
import { sessionsWide, showSessions, wideSessions } from './chrome/wide-sessions.js';
import { drawModels, modelsDump, modelsPanel } from './chrome/models-panel.js';
import { closeSettings, drawSettings, openSettings, settingsSheet } from './chrome/settings.js';
import { ordered } from './chrome/fallback.js';
import { drawKeys, pickShortcut } from './chrome/shortcuts.js';
import { drawLogin, loginPanel } from './chrome/login.js';
import { showNotice } from './chrome/notices.js';
import { drawLinked, linkedDump, linkedPeek } from './chrome/linked.js';
import { chatDump, chatPopup, takeChat } from './chrome/linked-chat.js';
import { CAPABILITY_TITLES, keysPanel, shared, sheet, shown, state } from './chrome/state.js';

// A press pulls a button's edges in by this much, never under this scale.
const PRESS_SHRINK_PX = 6;
const PRESS_SCALE_MIN = 0.94;
let keyAt = -Infinity, forwardOnly = false;

// The elements index.html does not carry: placed once, beside the ones app.js keeps drawing until it lets go of them.
function place() {
  const status = $('status');
  const pill = make('span', 'pill');
  pill.id = 'status-pill';
  const word = $('status-text');
  word.replaceWith(pill);
  pill.append(word);
  const doing = make('span');
  doing.id = 'status-doing';
  const elapsedNode = make('span');
  elapsedNode.id = 'status-elapsed';
  const actions = make('span');
  actions.id = 'status-actions';
  status.append(elapsedNode, actions, doing);
  const note = make('p');
  note.id = 'status-note';
  note.hidden = true;
  const permission = make('section', 'dialog light');
  permission.id = 'permission';
  permission.hidden = true;
  status.before(permission);
  status.before(loginPanel());
  const loading = loadingBar();
  const linked = make('span');
  linked.id = 'status-linked';
  status.append(...loading.words, linked);
  status.after(note, loading.bar);
  const tasks = make('section');
  tasks.id = 'tasks';
  const header = make('header');
  header.append(make('span', 'name', 'SESSIONS'), make('span', 'count'));
  const bar = make('div', 'bar');
  tasks.append(bar);
  // The card stays marked as this window's own: the window the click brings up marks its card, and a mark moved
  // here would still be on the other card once he comes back, so his next click on this one changed nothing.
  cardBar(bar, { moved: flowing, onChoose: card => {
    const { id } = card.dataset;
    if (sessionsWide()) showSessions(false, drawTasks);
    post({ type: 'focus', id, scroll: tasks.scrollTop });
    shown.tasks = '';
    drawTasks();
  } });
  // The page scrolls the bar itself: scrolled by WebKit's compositor, it was seen drawn a row away from where its
  // cards answered the pointer.
  tasks.addEventListener('wheel', event => { tasks.scrollTop += event.deltaY; }, { passive: true });
  const layer = make('div', 'pop');
  layer.id = 'popover';
  layer.hidden = true;
  const words = make('p');
  words.id = 'update-words';
  words.ariaHidden = 'true';
  const veil = make('div');
  veil.id = 'settings-veil';
  veil.hidden = true;
  // The press that shuts the delete question leaves the sheet open, as its Escape does.
  let asking = false;
  addEventListener('pointerdown', () => { asking = Boolean(sheet.ask); }, true);
  veil.addEventListener('click', () => asking || closeSettings());
  const ask = make('div');
  ask.id = 'settings-ask';
  ask.role = 'alertdialog';
  ask.hidden = true;
  // The left column: Sessions over Models over the machine's memory and disk.
  const left = make('div');
  left.id = 'side-left';
  left.append(sessionPanel(header, tasks), modelsPanel(), machinePanel());
  document.body.append(left, layer, veil, settingsSheet(), ask, words, agentsList(), linkedPeek(), chatPopup());
  wideSessions(drawTasks);
}

function agentsList() {
  const list = make('div', 'peek-bubble');
  list.id = 'agents-list';
  list.ariaHidden = 'true';
  return list;
}

// The folder, then the app's name; the core puts it on the window.
function drawTitle() {
  const folder = (state.meta.cwd || '').split('/').filter(Boolean).pop();
  const title = folder ? `${folder} · Vibe Code X` : 'Vibe Code X';
  document.title = title;
  if (title === shown.title) return;
  shown.title = title;
  post({ type: 'title', text: title });
}

function take(message) {
  if (message.type === 'full') {
    // A whole new state shows its words at once; only a change within one swaps in.
    shown.status = '';
    shown.chips.clear();
    state.rows = new Map(message.rows.map(row => [row.id, row]));
    state.order = message.rows.map(row => row.id);
  } else if (message.type === 'patch') {
    for (const row of message.rows || []) {
      if (!state.rows.has(row.id) && !message.order) state.order.push(row.id);
      state.rows.set(row.id, row);
    }
    if (message.order) {
      state.order = message.order.filter(id => state.rows.has(id));
      for (const id of [...state.rows.keys()]) if (!message.order.includes(id)) state.rows.delete(id);
    }
  } else if (message.type === 'link' || message.type === 'notice') showNotice(message);
  else if (message.type === 'progress') state.progress = message.label ? message : null;
  else if (message.type === 'update') state.update = message.words ? message : null;
  else if (message.type === 'tasks') state.tasks = message.entries || [];
  else if (message.type === 'linkedRequests') state.linkedRequests = message.requests;
  else if (message.type === 'agentCounts') {
    state.agentCounts = message.counts;
    state.agents = message.agents || [];
  }
  else if (message.type === 'linkedSessions') state.linkedSessions = message.sessions;
  else if (message.type === 'linkedChat') takeChat(message);
  else if (message.type === 'tasksScroll') $('tasks').scrollTop = message.top;
  else if (message.type === 'windowKey') keyAt = performance.now();
  else if (message.type === 'quota') {
    state.quota = message.lines || [];
    state.quotaAccount = message.accountId || null;
  }
  else if (message.type === 'machine') state.machine = message;
  else if (message.type === 'settings') state.settings = ordered(message);
  else if (message.type === 'shortcuts') window.vcxKeys.take(message.shortcuts);
  // A typed /settings: the core asks the page to open the sheet.
  else if (message.type === 'login') {
    state.login = message.text ? message : null;
    // A sign-in that ended may have added an account.
    if (sheet.open) post({ type: 'settings' });
  }
  if (message.meta) {
    // A reconnection may have moved the window to another account, which the sheet names.
    if (sheet.open && message.meta.ready && !state.meta.ready) post({ type: 'settings' });
    state.meta = message.meta;
  }
  if (![...(state.meta.requests || []), ...(state.linkedRequests || [])].some(request => request.id === shared.answering)) shared.answering = null;
}

function draw() {
  tick();
  drawStatus();
  drawLinked();
  askDebateQuota();
  drawBar();
  drawPermission();
  drawTasks();
  drawTitle();
  drawSession();
  drawModels();
  drawMachine();
  drawSettings();
  drawLogin();
  if (shared.popover) drawPopover();
  if (!state.update) showUpdateWords(false);
  if (!state.agents?.length) showAgents(false);
}

// What the chrome shows, for a windowless check to read.
function dump() {
  const text = id => ($(id) && !$(id).hidden ? $(id).textContent : null);
  const bar = [...$('chips').querySelectorAll('[data-chip]:not([data-ghost])')].map(node => ({ kind: node.dataset.chip, text: node.textContent, color: node.style.getPropertyValue('--tint') }));
  const card = $('permission');
  const cards = [...$('tasks').querySelectorAll('.card:not([data-ghost])')];
  return {
    status: text('status-text'), tone: $('status').dataset.tone, doing: text('status-doing'), actions: text('status-actions'), elapsed: text('status-elapsed'), note: text('status-note'),
    chips: bar, linked: { ...linkedDump(), chat: chatDump() }, title: document.title, notice: [...$('notice').children].map(c => c.textContent).join(' ') || null, popover: shared.popover && { kind: shared.popover, text: $('popover').innerText },
    permission: card.hidden ? null : { request: card.dataset.request, text: card.innerText, disabled: [...card.querySelectorAll('button')].filter(node => node.disabled).map(node => node.dataset.decision) },
    tasks: cards.map(node => ({ text: node.textContent, state: node.dataset.state, current: node.hasAttribute('aria-current') })),
    groups: [...$('tasks').querySelectorAll('.bar-head:not([data-ghost])')].map(node => node.textContent),
    models: modelsDump(),
    capabilities: [...$('settings').querySelectorAll('.card[data-count]')].map(node => ({ title: node.dataset.card, count: Number(node.dataset.count), open: sheet.open && sheet.tab === node.dataset.card })),
    capability: sheet.open && CAPABILITY_TITLES.includes(sheet.tab) ? (panel => ({
      title: sheet.tab,
      rows: [...panel.querySelectorAll('.item:not([hidden])')].map(node => node.innerText.trim().split('\n').filter(Boolean)),
      none: panel.querySelector('.none').hidden ? null : panel.querySelector('.none').textContent,
    }))($('settings').querySelector('.panel.on')) : null,
    settings: sheet.open ? {
      tab: sheet.tab,
      parts: [...$('settings').querySelectorAll('.panel.on .band')].map(node => node.innerText.trim().split('\n').filter(Boolean)),
      rows: [...$('settings').querySelectorAll('.panel.on .part-body > *')].map(node => node.innerText.trim().split('\n').filter(Boolean)),
      pressed: [...$('settings').querySelectorAll('.panel.on .choice[aria-pressed=true]')].map(node => node.textContent),
      fields: [...$('settings').querySelectorAll('.panel.on .entry input')].map(node => node.value || node.placeholder),
    } : null,
    login: text('login') && { title: $('login').querySelector('.bar p').textContent, text: $('login').querySelector('.body').textContent, button: $('login').querySelector('.foot button').textContent },
    sessionID: { label: [...$('session-id').querySelectorAll('b:not([hidden])')].map(node => node.textContent).join(''), disabled: $('session-id').disabled },
  };
}

place();
const inner = window.vcx.receive;
window.vcx.receive = message => {
  take(message);
  inner(message);
  draw();
};
document.addEventListener('click', close);
document.addEventListener('click', () => keysPanel.picked && pickShortcut(null));
// Another window changed a shortcut, or this one did: the panel shows it, a name being typed left alone.
document.addEventListener('vcx:keys', () => sheet.open && keysPanel.editing !== 'name' && drawKeys());
// The click that brings the window forward reaches the page (Rust `front`): it acts on the side panel, so a task
// card answers at once, and anywhere else it only brings the window forward. It is the one press older than the
// news of the window coming forward.
for (const kind of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) {
  addEventListener(kind, event => {
    if (kind === 'pointerdown') forwardOnly = event.timeStamp <= keyAt && !event.target.closest?.('aside');
    // A click from the keyboard (no press count) follows no press.
    if (!forwardOnly || (kind === 'click' && !event.detail)) return;
    event.preventDefault();
    event.stopImmediatePropagation();
  }, true);
}
// A pressed button shrinks by a few points whatever its width.
document.addEventListener('pointerdown', event => {
  const node = event.target.closest?.('.react');
  if (node) node.style.setProperty('--press', String(Math.max(PRESS_SCALE_MIN, 1 - PRESS_SHRINK_PX / Math.max(node.offsetWidth, 1))));
}, true);
document.addEventListener('vcx:sent', () => showNotice({ type: 'notice', text: '' }));
document.addEventListener('keydown', event => {
  if (window.vcxKeys.is(event, 'settings')) {
    event.preventDefault();
    return sheet.open ? closeSettings() : openSettings();
  }
  if (!window.vcxKeys.is(event, 'close') || !(shared.popover || sheet.open)) return;
  if (sheet.ask) return sheet.ask();
  event.preventDefault();
  event.stopPropagation();
  if (sheet.open) closeSettings();
  else {
    shared.popover = null;
    drawPopover();
  }
}, true);
window.vcxChrome = { dump, setClock: next => { shared.clock = next; drawStatus(); } };
draw();

// The settings sheet and its tabs.

import { $, make } from '../dom.js';
import { icon, post } from './parts.js';
import { cardBar, copyCheck } from './widgets.js';
import { chips } from './bar.js';
import { drawPopover } from './popovers.js';
import { capabilityList, roundButton } from './capabilities.js';
import { fact, part } from './fields.js';
import { accountSettings } from './accounts.js';
import { fallbackSettings } from './fallback.js';
import { pickShortcut, shortcutRows } from './shortcuts.js';
import { CAPABILITIES, CAPABILITY_TITLES, REDUCED_MOTION_MS, SETTINGS_LABELS, shared, sheet, state } from './state.js';

// The sheet zooms in from 108 % and unblurs (template 22, "Zooms in from 108% and unblurs"), on a slow-start curve
// so its fade shows from the start; it goes faster, speeding up.
const ZOOM_IN_MS = 400;
const ZOOM_OUT_MS = 250;
const ZOOM_FROM = 1.08;
const ZOOM_BLUR_PX = 8;
const ZOOM_IN_EASING = 'cubic-bezier(.4, 0, .2, 1)';
const ZOOM_OUT_EASING = 'cubic-bezier(.4, 0, 1, 1)';
const SETTINGS_GROUPS = [['This window', ['Session']], ['Agents', ['Accounts', 'Fallback']], ['VCX', ['Background', 'Keys']], ['Loaded', CAPABILITY_TITLES]];
const SETTINGS_TABS = SETTINGS_GROUPS.flatMap(([, names]) => names);
const SETTINGS_GLYPHS = { Session: 'terminal', Accounts: 'user', Fallback: 'order', Background: 'activity', Keys: 'keyboard',
  ...Object.fromEntries(CAPABILITIES.map(([title, , glyph]) => [title, glyph])) };
// The status bar's pills the Session tab tells, under the names the sheet gives them.
const PILL_NAMES = { model: 'Model', directory: 'Directory', mode: 'Mode', agents: 'Agents', tokens: 'Context', usage: 'Usage', repo: 'Repository', pullRequest: 'Pull request' };

// The Settings sheet, as the bar dialog (WT-072): the side bar of cards (WT-050) picks a panel, its glass running
// into it; every part of a panel is a block (WT-080).
export function settingsSheet() {
  const node = make('section', 'dialog');
  node.id = 'settings';
  node.hidden = true;
  node.role = 'dialog';
  node.ariaLabel = 'Settings';
  const bar = make('header', 'bar');
  const title = make('div');
  title.append(make('p', '', 'Settings'));
  const copy = make('button', 'b b-outline');
  copy.type = 'button';
  copy.id = 'session-id';
  copy.innerHTML = `<span><b>SESSION ID</b><b hidden>COPIED</b></span>${icon('copy')}${icon('check').replace('<svg', '<svg hidden')}`;
  copyCheck(copy, () => state.meta.threadID || '');
  bar.append(title, copy, roundButton('Close settings', closeSettings));
  const nav = make('nav', 'side');
  nav.ariaLabel = 'Settings section';
  for (const [group, names] of SETTINGS_GROUPS) {
    const section = make('section', 'bar-group');
    section.append(make('h2', 'bar-head', group));
    for (const name of names) {
      const card = make('button', 'card');
      card.type = 'button';
      card.dataset.card = name;
      if (CAPABILITY_TITLES.includes(name)) card.dataset.count = '0';
      card.innerHTML = `<span class="card-glass" aria-hidden="true"></span>${icon(SETTINGS_GLYPHS[name], 'glyph')}`;
      card.append(make('span', 'name', SETTINGS_LABELS[name] || name));
      section.append(card);
    }
    nav.append(section);
  }
  const panels = make('div', 'panels');
  for (const name of SETTINGS_TABS) {
    const panel = make('div', 'panel');
    panel.dataset.tab = name;
    panel.role = 'region';
    panel.ariaLabel = name;
    panels.append(panel);
  }
  const body = make('div', 'body');
  body.append(nav, panels);
  node.append(bar, body);
  sheet.choose = cardBar(nav, { onChoose: card => showPanel(card.dataset.card) });
  return node;
}

function showPanel(name) {
  sheet.tab = name;
  for (const panel of $('settings').querySelectorAll('.panel')) panel.classList.toggle('on', panel.dataset.tab === name);
}

export function openSettings(tab = SETTINGS_TABS[0]) {
  const opening = !sheet.open;
  shared.popover = null;
  drawPopover();
  sheet.open = true;
  sheet.signature = '';
  sheet.adding = false;
  $('settings-veil').hidden = false;
  // The core answers with the accounts, the limits, Qwen and what runs in the background.
  post({ type: 'settings' });
  // Each account's week, for its block.
  post({ type: 'quota' });
  // The other providers' model lists, for each login's default model.
  post({ type: 'refresh', what: 'providers' });
  drawSettings();
  sheet.choose($('settings').querySelector(`.card[data-card="${tab}"]`));
  showPanel(tab);
  $('settings').focus();
  if (opening) zoomSheet(true);
}

export function closeSettings() {
  pickShortcut(null);
  if (!sheet.open) return;
  sheet.open = false;
  zoomSheet(false);
}

// ---- Effect: zoom and blur popup (template 22) ----
// Opens or closes the sheet and its veil on one clock and one curve. Opening, the sheet settles from ZOOM_FROM of its
// size to its own, unblurring and fading in from 0; held for its first paint, else that paint eats the start of the
// zoom. Closing, it grows back, blurs and fades out.
function zoomSheet(open) {
  const node = $('settings'), veil = $('settings-veil');
  sheet.motions?.forEach(motion => motion.cancel());
  node.hidden = veil.hidden = false;
  node.style.pointerEvents = veil.style.pointerEvents = open ? '' : 'none';
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const shut = still ? { opacity: 0 } : { opacity: 0, scale: ZOOM_FROM, filter: `blur(${ZOOM_BLUR_PX}px)` };
  const shown = still ? { opacity: 1 } : { opacity: 1, scale: 1, filter: 'blur(0)' };
  const way = { duration: still ? REDUCED_MOTION_MS : open ? ZOOM_IN_MS : ZOOM_OUT_MS, easing: open ? ZOOM_IN_EASING : ZOOM_OUT_EASING, fill: 'both' };
  const motions = [veil.animate({ opacity: open ? [0, 1] : [1, 0] }, way), node.animate(open ? [shut, shown] : [shown, shut], way)];
  sheet.motions = motions;
  if (open) {
    motions.forEach(motion => motion.pause());
    // A check that finished them meanwhile must not see them start again.
    requestAnimationFrame(() => requestAnimationFrame(() => motions.forEach(motion => motion.playState === 'paused' && motion.play())));
  }
  Promise.all(motions.map(motion => motion.finished)).then(() => {
    motions.forEach(motion => motion.cancel());
    sheet.motions = null;
    if (!open) node.hidden = veil.hidden = true;
  }, () => {});
}
// ---- End of effect ----

// The command goes into the composer, which opens its palette on it.
export function showCommands(text, keepEmpty = false) {
  closeSettings();
  window.composer.showCommands(text, keepEmpty);
}

// The window's status bar, pill for pill, in the sheet's rows, the running model first. It only tells: each one is
// changed from its pill.
function sessionSettings() {
  const shown = chips().flatMap(chip => chip.rows ? chip.rows[0] : [chip]).filter(chip => PILL_NAMES[chip.kind]).sort((a, b) => (b.kind === 'model') - (a.kind === 'model'));
  return [part('This window', shown.map(chip => fact(PILL_NAMES[chip.kind], chip.text)))];
}

export function redrawSettings() {
  sheet.signature = '';
  drawSettings();
}

function job(title, status, detail) {
  return part(title, [make('p', 'about', detail)], status);
}

function backgroundJobs() {
  const known = state.settings || {}, meta = state.meta, account = known.account || 'the account';
  const running = meta.backgroundTasks || 0;
  const own = window.vcxProviders.of(meta);
  const tasks = own?.leavesWork
    ? [job('Agent background tasks', running ? `${running} running` : 'None running', `Commands and subagents ${own.label} left running after its reply. Subagents keep spending ${account}'s tokens; when either finishes, ${own.label} starts a turn by itself.`)]
    : [part('', [make('p', 'about', `Nothing in this window: only ${window.vcxProviders.anyOf(({ leavesWork }) => leavesWork)} leaves work running after its reply.`)])];
  return [
    part('', [make('p', 'about', 'Work VCX starts without a prompt from you. Each one spends tokens on the account named.')]),
    ...tasks,
  ];
}

export function drawSettings() {
  const node = $('settings');
  if (!sheet.open) return;
  node.hidden = false;
  // A list being dragged is not redrawn under the pointer; its drop draws it. Nor is a field he is typing in.
  if (node.querySelector('.rank .held, .entry input:focus, .shortcut input:focus, .cap input:focus')) return;
  const signature = JSON.stringify([state.meta, state.settings, state.rows.size, state.login, state.quota]);
  if (signature === sheet.signature) return;
  sheet.signature = signature;
  const content = { Session: sessionSettings, Accounts: accountSettings, Fallback: fallbackSettings, Background: backgroundJobs, Keys: shortcutRows,
    ...Object.fromEntries(CAPABILITY_TITLES.map(title => [title, () => capabilityList(title)])) };
  // The keyboard keeps its place: the redraw replaces the row that had the focus.
  const reachable = () => [...node.querySelectorAll('.panel.on :is(button, input, [tabindex])')], held = reachable().indexOf(document.activeElement);
  for (const panel of node.querySelectorAll('.panel')) panel.replaceChildren(...content[panel.dataset.tab]());
  if (held >= 0) (reachable()[held] || node).focus();
}

// The status bar: its chips, packed in the width it has.

import { $, make } from '../dom.js';
import { barPercent, button, cutWords, icon, post, progress, setPill } from './parts.js';
import { contextChip, directoryLabel, modelLoading, modelStatus, repositoryColor, repositoryLabel, showsUsage, usageChip } from './facts.js';
import { debateModels, debateRow } from './debate.js';
import { openQuota, statusCommand, toggle } from './popovers.js';
import { openSettings } from './settings.js';
import { PICK_SPINNER_MS, pickCommand, pickedModel } from './picked.js';
import { COLORS, NO_FIGURE, shown, state } from './state.js';

// The update comes in from the left, the pull request from the right.
const CHIP_SIDES = { update: -1, pullRequest: 1, agents: 1 };
const CHIP_SLIDE_MS = 280;
// A chip's word fades out and in, then its width follows: short, as it answers a click.
const CHIP_SWAP_MS = 180;
const UPDATE_BUBBLE_GAP_PX = 6;

// The bar's chips as plain data, in the bar's order; after a debate, the model's, its tokens and its usage are
// the first of the rows `models` holds, one per model.
export function chips() {
  const meta = state.meta, list = [];
  if (state.update) list.push({ kind: 'update', glide: true, label: 'updating', text: cutWords(state.update.words || ''), fraction: state.update.fraction || 0 });
  list.push({ kind: 'settings', text: '', icon: 'settings', label: 'Settings', color: COLORS.plain });
  list.push({ kind: 'directory', text: directoryLabel(meta), color: COLORS.directory });
  const model = { kind: 'model', text: modelStatus(meta), color: COLORS.model, loading: modelLoading(meta), ...pickedModel() };
  const tokens = contextChip(meta), usage = showsUsage(meta) ? usageChip(meta) : null, others = [...debateModels()];
  if (others.length) list.push({ kind: 'models', rows: [[model, tokens, usage || { kind: 'usage', text: `${NO_FIGURE} wk`, color: COLORS.plain }], ...others.map(([name, turn]) => debateRow(name, turn))] });
  else list.push(model);
  if (meta.activeMode && meta.activeMode !== 'bypass') list.push({ kind: 'mode', text: 'ask', color: COLORS.mode });
  const counts = state.agentCounts || {}, agents = state.agents || [];
  if (agents.length > 1 || agents.some(agent => agent.subagents.length)) {
    // The local ones come last.
    const listed = [...window.vcxProviders.all].sort((a, b) => a.local - b.local).filter(({ name }) => counts[name]);
    if (listed.length) list.push({ kind: 'agents', text: listed.map(({ name, short }) => `${counts[name]} ${short}`).join(', '), color: COLORS.agents });
  }
  if (!others.length) list.push(tokens, ...(usage ? [usage] : []));
  if (meta.branch) list.push({ kind: 'repo', text: repositoryLabel(meta), color: repositoryColor(meta) });
  if (meta.pullRequest) list.push({ kind: 'pullRequest', text: meta.pullRequest, color: COLORS.pullRequest });
  return list;
}

const CHIP_ACTIONS = {
  settings: () => openSettings(),
  directory: () => post({ type: 'chooseDirectory' }),
  model: () => toggle('model'),
  mode: () => statusCommand('/perms '),
  tokens: () => openQuota(false),
  usage: () => openQuota(true),
  repo: () => post({ type: 'command', text: '/repo' }),
  pullRequest: () => state.meta.pullRequestURL && post({ type: 'open', href: state.meta.pullRequestURL }),
};

// A chip's fill: its colour washed into white, as the status pill washes its sheet colour.
function wash(color) {
  return `color-mix(in srgb, ${color} 22%, white)`;
}

function newChip(spec) {
  if (spec.glide) {
    const node = make('span', 'pill glide');
    const bar = make('div', 'pg');
    bar.setAttribute('role', 'progressbar');
    bar.append(make('div', 'pg-bar'));
    node.append(make('span'), bar);
    if (spec.kind === 'update') {
      node.addEventListener('pointerenter', () => showUpdateWords(true));
      node.addEventListener('pointerleave', () => showUpdateWords(false));
    }
    return node;
  }
  const action = CHIP_ACTIONS[spec.kind];
  const node = action ? button('pill react', '', action) : make('span', 'pill');
  node.style.setProperty('--dur', `${CHIP_SWAP_MS}ms`);
  node.append(make('span'));
  if (spec.icon) {
    node.firstElementChild.innerHTML = icon(spec.icon, 'glyph');
    node.ariaLabel = spec.label;
  }
  if (spec.kind === 'agents') {
    node.addEventListener('pointerenter', () => showAgents(true));
    node.addEventListener('pointerleave', () => showAgents(false));
  }
  return node;
}

function drawGlide(node, label, text, fraction) {
  node.firstElementChild.replaceChildren(make('b', '', label));
  if (text) node.firstElementChild.append(make('span', 'dim', ' · '), text);
  progress(node.querySelector('.pg'), barPercent(fraction));
}

// Each chip stays the same node while its kind is in the bar, so a new word swaps in as the status pill does.
function drawChip(spec) {
  const known = shown.chips.get(spec.kind);
  const node = known ? known.node : newChip(spec);
  node.dataset.chip = spec.kind;
  if (spec.glide) {
    drawGlide(node, spec.label, spec.text, spec.fraction);
  } else {
    node.style.setProperty('--tint', spec.color);
    node.classList.toggle('loading', !!spec.loading);
    if (spec.title) node.title = spec.title;
    else node.removeAttribute('title');
    if (known && known.text !== spec.text && spec.kind !== 'tokens') setPill(node, spec.text, wash(spec.color), CHIP_SWAP_MS).then(packBar);
    else {
      if (!spec.icon) node.querySelector('span').textContent = spec.text;
      node.style.setProperty('--fill', wash(spec.color));
    }
  }
  shown.chips.set(spec.kind, { node, text: spec.text });
  return node;
}

function separator(kind) {
  if (!shown.separators.has(kind)) {
    const node = make('span', 'sep', '|');
    node.ariaHidden = 'true';
    shown.separators.set(kind, node);
  }
  return shown.separators.get(kind);
}

// One line per model, its pills joined by a rule that ends where the next column starts; a new line opens its height
// as it fades in, so the message box glides up instead of jumping.
function drawModels(spec) {
  const known = shown.chips.get(spec.kind), node = known ? known.node : make('div');
  node.dataset.group = spec.kind;
  const cells = spec.rows.flatMap(row => row.map((chip, index) => {
    const pill = drawChip(chip);
    pill.style.order = pill.style.marginRight = '';
    if (pill.parentElement?.classList.contains('cell')) return pill.parentElement;
    const cell = make('div', 'cell');
    cell.append(pill);
    if (index < row.length - 1) cell.append(make('i', 'rule'));
    return cell;
  }));
  const entering = shown.kinds ? cells.filter(cell => !node.contains(cell)) : [];
  if (cells.length !== node.children.length || cells.some((cell, index) => node.children[index] !== cell)) node.replaceChildren(...cells);
  shown.chips.set(spec.kind, { node });
  return { node, entering };
}

function openRows(cells) {
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const closed = still ? { opacity: 0 } : { opacity: 0, height: 0, marginTop: 0, overflow: 'clip' };
  for (const cell of cells) {
    // The session's own pills were in the bar already: only the other models' lines open.
    if (!cell.firstElementChild.dataset.chip.includes(':')) continue;
    const open = still ? { opacity: 1 } : { opacity: 1, height: `${cell.offsetHeight}px`, marginTop: getComputedStyle(cell).marginTop, overflow: 'clip' };
    cell.animate([closed, open], { duration: CHIP_SLIDE_MS, easing: 'ease-out' });
  }
}

let barObserver = null, barWidth = 0;

// A chip's width once its word swap ends: `setPill` animates the width from the old word's.
function finalWidth(node) {
  const grow = node.getAnimations().map(animation => animation.effect.getKeyframes().at(-1)?.width).find(Boolean);
  return grow ? parseFloat(grow) : node.getBoundingClientRect().width;
}

// The "|" between two chips of a row, if they have one: the settings and directory chips have none of their own.
function separatorBetween(before, chip) {
  return shown.separators.get(CHIP_SIDES[before.dataset.chip] < 0 ? before.dataset.chip : chip.dataset.chip || chip.dataset.group);
}

// Each chip goes on the first row it still fits in, so a short chip after a wrapped long one moves up, and a "|"
// shows only between two chips of the same row. The bar's flex order places them; the last chip of a row takes the
// rest of the row as its margin, so the browser breaks the row where this did.
function packBar() {
  const bar = $('chips'), style = getComputedStyle(bar);
  const room = bar.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
  const gap = parseFloat(style.columnGap) || 0;
  const live = [...bar.children].filter(node => !node.dataset.ghost);
  const chips = live.filter(node => !node.classList.contains('sep')), seps = live.filter(node => node.classList.contains('sep'));
  for (const node of live) Object.assign(node.style, { order: '', marginRight: '' });
  for (const sep of seps) sep.hidden = false;
  const sepWidth = seps.length ? seps[0].getBoundingClientRect().width : 0;
  const rows = [];
  for (const chip of chips) {
    const width = finalWidth(chip), step = row => gap + (separatorBetween(row.chips.at(-1), chip) ? sepWidth + gap : 0) + width;
    const row = rows.find(row => row.used + step(row) <= room);
    if (row) row.used += step(row), row.chips.push(chip);
    else rows.push({ used: width, chips: [chip] });
  }
  const shownSeps = new Set();
  let order = 0;
  for (const row of rows) {
    row.chips.forEach((chip, index) => {
      const sep = index > 0 && separatorBetween(row.chips[index - 1], chip);
      if (sep) sep.style.order = order++, shownSeps.add(sep);
      chip.style.order = order++;
    });
    if (row !== rows.at(-1)) row.chips.at(-1).style.marginRight = `${Math.max(0, Math.floor(room - row.used) - 1)}px`;
  }
  for (const sep of seps) sep.hidden = !shownSeps.has(sep);
  barWidth = bar.clientWidth;
  if (!barObserver) (barObserver = new ResizeObserver(() => bar.clientWidth !== barWidth && packBar())).observe(bar);
}

// A "|" between chips, after the update, before the others.
function barNodes(list, models) {
  return list.flatMap(spec => {
    const chip = spec.rows ? models.node : drawChip(spec);
    if (spec.kind === 'settings' || spec.kind === 'directory') return [chip];
    return CHIP_SIDES[spec.kind] < 0 ? [chip, separator(spec.kind)] : [separator(spec.kind), chip];
  });
}

// A chip that comes or goes slides from its side as it fades, a separator only fades; opacity alone when motion is reduced.
function slide(node, side, entering) {
  const still = !side || matchMedia('(prefers-reduced-motion: reduce)').matches;
  const away = still ? { opacity: 0 } : { opacity: 0, translate: `${side * 100}% 0` };
  const here = still ? { opacity: 1 } : { opacity: 1, translate: '0 0' };
  return node.animate(entering ? [away, here] : [here, away], { duration: CHIP_SLIDE_MS, easing: 'ease-out', fill: entering ? 'none' : 'forwards' });
}

// A chip that goes leaves its place at once and fades over it as the others glide to their new places.
export function drawBar() {
  const bar = $('chips'), list = chips(), kinds = new Set(list.flatMap(spec => [spec, ...(spec.rows || []).flat()]).map(spec => spec.kind)), before = shown.kinds;
  const placed = new Map([...bar.children].map(node => [node, { left: node.offsetLeft, top: node.offsetTop }]));
  const leaving = [];
  for (const [kind, known] of [...shown.chips]) {
    if (kinds.has(kind)) continue;
    shown.chips.delete(kind);
    if (before && CHIP_SIDES[kind] && placed.has(known.node)) leaving.push([known.node, CHIP_SIDES[kind]]);
    const sep = shown.separators.get(kind);
    if (before && CHIP_SIDES[kind] && placed.has(sep)) leaving.push([sep, 0]);
  }
  for (const kind of [...shown.separators.keys()]) if (!kinds.has(kind)) shown.separators.delete(kind);
  for (const [node] of leaving) {
    const at = placed.get(node);
    node.dataset.ghost = '1';
    Object.assign(node.style, { position: 'absolute', left: `${at.left}px`, top: `${at.top}px`, margin: '0', pointerEvents: 'none' });
  }
  const grouped = list.find(spec => spec.rows), models = grouped && drawModels(grouped);
  const nodes = barNodes(list, models);
  const wanted = [...nodes, ...[...bar.children].filter(node => node.dataset.ghost)];
  // app.js still draws its own chips into the bar on each state; they are replaced until it stops.
  if (wanted.length !== bar.children.length || wanted.some((node, index) => bar.children[index] !== node)) bar.replaceChildren(...wanted);
  packBar();
  if (models) openRows(models.entering);
  for (const [node, side] of leaving) slide(node, side, false).finished.then(() => node.remove(), () => {});
  const moved = before && (leaving.length > 0 || list.some(spec => CHIP_SIDES[spec.kind] && !before.has(spec.kind)));
  shown.kinds = kinds;
  if (!moved) return;
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  for (const node of nodes) {
    const from = placed.get(node);
    if (!from) slide(node, CHIP_SIDES[node.dataset.chip] || 0, true);
    else if (!still) {
      const x = from.left - node.offsetLeft, y = from.top - node.offsetTop;
      if (x || y) node.animate([{ translate: `${x}px ${y}px` }, { translate: '0 0' }], { duration: CHIP_SLIDE_MS, easing: 'ease-out', composite: 'add' });
    }
  }
}

// A bubble over the bar while the pointer is on a chip.
function overChip(bubble, chip, showing, fill) {
  if (showing) {
    // From the layout, not the chip's box: it may still be sliding in.
    const bar = $('chips'), at = bar.getBoundingClientRect();
    fill();
    bubble.style.left = `${at.left + chip.offsetLeft}px`;
    bubble.style.bottom = `${innerHeight - at.top - chip.offsetTop + UPDATE_BUBBLE_GAP_PX}px`;
  }
  bubble.classList.toggle('on', showing);
}

// The update's whole sentence.
export function showUpdateWords(on) {
  const bubble = $('update-words'), chip = shown.chips.get('update')?.node;
  overChip(bubble, chip, on && !!state.update && !!chip, () => { bubble.textContent = state.update.words || ''; });
}

function sessionHead(name) {
  const head = make('p', 'peek-head');
  head.append(make('b', '', name));
  return head;
}

// Each counted session, then what each of its sub-agents works on.
export function showAgents(on) {
  const bubble = $('agents-list'), chip = shown.chips.get('agents')?.node, agents = state.agents || [];
  overChip(bubble, chip, on && !!chip && agents.length > 0, () => bubble.replaceChildren(...agents.flatMap(agent => [
    sessionHead(agent.name),
    ...(agent.subagents.length ? agent.subagents.map(task => make('p', 'peek-sub', task)) : [make('p', 'peek-none', 'No sub-agents')]),
  ])));
}

document.addEventListener('vcx:command', event => {
  if (!pickCommand(event.detail)) return;
  drawBar();
  setTimeout(drawBar, PICK_SPINNER_MS);
});

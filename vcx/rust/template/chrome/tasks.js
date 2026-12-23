// The task bar: every session, by project.

import { $, make } from '../dom.js';
import { barPercent } from './parts.js';
import { shown, state } from './state.js';
import { drawColumns, fitWide, sessionsWide } from './wide-sessions.js';

const TASK_STATES = { working: 'working', ready: 'ready', waiting: 'waiting for you', failed: 'needs attention', pending: 'background agents running', fresh: 'new',
  detached: 'window closed, still running', linked: 'linked sessions working' };
// Fleet's session tints, pending and failed swapped (a waiting window is orange here), working a red apart from that orange (18/12); fresh has no hue there, grey on this white panel.
// Linked: the window is free while its linked sessions work, in the rule sentence template's violet (17/12: "it should be purple").
const TASK_COLORS = { working: 'rgb(214 40 28)', ready: 'rgb(61 209 89)', waiting: 'rgb(69 158 255)', failed: 'rgb(179 122 255)', pending: 'rgb(255 158 38)',
  fresh: 'rgb(150 150 150)', detached: 'rgb(150 150 150)', linked: 'var(--linked)' };

// Projects in the order their first window opened, each keeping its windows' order (18/12: a busy project moving
// under the others reordered the panel under him; reverted).
function groups(entries) {
  const order = [];
  for (const entry of entries) if (!order.includes(entry.group)) order.push(entry.group);
  return order.map(group => ({ group, entries: entries.filter(entry => entry.group === group) }));
}

// Fleet's sub-cards: inside a project, each sub-project's windows under its name, the project's own windows first.
function subgroups(entries) {
  const order = [''];
  for (const entry of entries) if (!order.includes(entry.sub || '')) order.push(entry.sub || '');
  return order.map(sub => ({ sub, entries: entries.filter(entry => (entry.sub || '') === sub) })).filter(part => part.entries.length);
}

function taskCard(entry) {
  const card = make('button', 'card');
  card.type = 'button';
  card.dataset.card = entry.id;
  card.dataset.id = entry.id;
  card.append(make('span', 'name'));
  paintCard(card, entry);
  return card;
}

function paintCard(card, entry) {
  const name = card.querySelector('.name');
  card.dataset.state = entry.state;
  card.style.setProperty('--full', TASK_COLORS[entry.state]);
  card.toggleAttribute('aria-current', Boolean(entry.current));
  card.toggleAttribute('data-loading', entry.progress != null);
  card.style.setProperty('--value', barPercent(entry.progress));
  card.setAttribute('aria-label', `${entry.task}, ${TASK_STATES[entry.state]}`);
  if (name.textContent !== entry.task) name.textContent = entry.task;
}

// A project's cards, each sub-project's name above its own.
function rowsOf(entries) {
  return subgroups(entries).flatMap(part => [...(part.sub ? [make('div', 'bar-sub', part.sub)] : []), ...part.entries.map(taskCard)]);
}

export function drawTasks() {
  const entries = (state.tasks || []).filter(entry => TASK_STATES[entry.state] && (sessionsWide() || !entry.elsewhere));
  // The sessions only the wide block shows come after the others, which keep their places.
  entries.sort((a, b) => Boolean(a.elsewhere) - Boolean(b.elsewhere));
  const signature = JSON.stringify(entries);
  if (signature === shown.tasks) return;
  shown.tasks = signature;
  const tasks = $('tasks'), bar = tasks.querySelector('.bar');
  // The same cards in the same places (a state, a name or the current window changed): they are repainted where
  // they stand, so the bar keeps its nodes, its scroll and its scroll bar instead of being rebuilt under the pointer.
  const grouped = groups(entries);
  const places = JSON.stringify(grouped.flatMap(part => part.entries.map(entry => [entry.id, entry.group, entry.sub || ''])));
  if (places === shown.taskPlaces) {
    for (const entry of entries) paintCard(bar.querySelector(`.card[data-id="${CSS.escape(entry.id)}"]:not([data-ghost])`), entry);
    return;
  }
  shown.taskPlaces = places;
  $('session').querySelector('header .count').textContent = entries.length ? String(entries.length) : '';
  const sections = grouped.map(({ group, entries }) => {
    const node = make('section', 'bar-group');
    if (grouped.length > 1) node.append(make('h2', 'bar-head', group.split('/').filter(Boolean).pop() || 'Uncategorized'));
    node.append(...rowsOf(entries));
    return node;
  });
  bar.hidden = !entries.length;
  if (sessionsWide()) drawColumns(bar, sections, new Set(sections.filter((_, at) => grouped[at].entries.some(entry => !entry.elsewhere))));
  else bar.replaceChildren(...sections);
  fitWide();
}

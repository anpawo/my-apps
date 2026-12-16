// What an agent did: each action with its clock and its body, read once opened.

import { firstLine, make } from '../dom.js';
import { bindFold } from './folds.js';
import { answerItem } from './answers.js';
import { drawing, nodeOf } from './rows.js';
import { place } from './sections.js';
import { SECONDS_PER_MINUTE, unfolded, workRows } from './state.js';

const CLOCK_MS = 1000;
const clocks = new Set();
// What a closed fold shows once opened, built only then: an action's command and output, a work block's rows.
const bodies = new WeakMap();
let clockTimer = 0;

function minutes(seconds) {
  const whole = Math.max(0, Math.floor(seconds));
  return `${Math.floor(whole / SECONDS_PER_MINUTE)}:${String(whole % SECONDS_PER_MINUTE).padStart(2, '0')}`;
}

function tick() {
  const now = Date.now() / CLOCK_MS;
  for (const clock of clocks) {
    if (clock.isConnected) clock.textContent = minutes(now - Number(clock.dataset.since));
    else clocks.delete(clock);
  }
  if (!clocks.size) {
    clearInterval(clockTimer);
    clockTimer = 0;
  }
}

const actionTemplate = make('details', 'action');
const actionSummary = make('summary');
actionSummary.append(make('span', 'icon'), make('span', 'title'));
actionTemplate.append(actionSummary);

function actionItem(item) {
  const action = actionTemplate.cloneNode(true);
  if (item.failed) action.className = 'action failed';
  action.firstElementChild.lastElementChild.textContent = item.title || item.type;
  bindFold(action, item.id, action.className);
  if (item.startedAt) {
    const clock = make('span', 'clock', minutes(Date.now() / CLOCK_MS - item.startedAt));
    clock.dataset.since = item.startedAt;
    clocks.add(clock);
    action.firstChild.append(clock);
    if (!clockTimer) clockTimer = setInterval(tick, CLOCK_MS);
  } else if (typeof item.seconds === 'number') {
    action.firstChild.append(make('span', 'clock', minutes(item.seconds)));
  }
  if (action.open) actionBody(action, item);
  else bodies.set(action, item);
  return action;
}

function actionBody(action, item) {
  if (item.command) action.append(make('pre', 'command', item.command));
  if (item.output) action.append(make('pre', 'output', item.output));
}

// Builds what a fold shows open, the first time it opens.
export function openBody(details) {
  const item = bodies.get(details);
  if (item) {
    bodies.delete(details);
    actionBody(details, item);
  }
  const blockRows = workRows.get(details);
  if (blockRows) place(details, [details.firstElementChild, ...blockRows.map(row => row.kind === 'assistant' ? stepNode(row) : nodeOf(row))]);
}

// A closed action whose item did not change keeps its node: a streamed update redraws its whole row.
function canKeepAction(action, old, item) {
  return action && old && item.type !== 'agentMessage' &&
    item.type === old.type && item.id === old.id &&
    !item.startedAt && !old.startedAt && !unfolded.has(item.id) &&
    item.failed === old.failed && item.title === old.title &&
    item.seconds === old.seconds && item.command === old.command &&
    item.output === old.output &&
    !action.open && !action.classList.contains('gliding') &&
    !action.classList.contains('opened');
}

export function actionContent(items, oldItems) {
  if (!oldItems) {
    return items.map(item => item.type === 'agentMessage' ? answerItem(item) : actionItem(item));
  }

  let cursor = drawing.firstElementChild;
  let children;
  for (let index = 0; index < items.length; index++) {
    const item = items[index];
    const next = cursor?.nextElementSibling ?? null;
    const child = item.type === 'agentMessage' ? answerItem(item) :
      canKeepAction(cursor, oldItems[index], item) ? cursor : actionItem(item);

    if (!children && child !== cursor) {
      children = [];
      for (let kept = drawing.firstElementChild; kept !== cursor; kept = kept.nextElementSibling) {
        children.push(kept);
      }
    }
    if (children) children.push(child);
    cursor = next;
  }

  if (children) return children;
  while (cursor) {
    const next = cursor.nextElementSibling;
    cursor.remove();
    cursor = next;
  }
  return null;
}

const stepNodes = new WeakMap();

function stepNode(row) {
  let node = stepNodes.get(row);
  if (!node) {
    node = make('div', 'steps');
    node.append(make('div', 'step', firstLine(row.items.map(item => item.html || '').join(''))));
    stepNodes.set(row, node);
  }
  return node;
}

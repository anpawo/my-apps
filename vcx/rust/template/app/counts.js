// The line between a question and its answer: a dot and a count for each of the turn's thoughts, actions and hooks,
// side by side (17/12: "put thoughts and actions on the same row"). A click on one, or the pointer on it with ⌘ held,
// opens the popup that holds all three, in blocks, at the one asked.

import { make } from '../dom.js';
import { reducedMotion } from './page.js';
import { openBody } from './actions.js';
import { counted, resting, turnSeconds, workBlock } from './work.js';
import { place } from './sections.js';
import { detailsOpen, openDetails, refreshDetails } from './turn-details.js';
import { GLIDE_EASING, sectionNodes, shared, workRows, WORK_GLIDE_MS } from './state.js';

const HOOK_MOMENTS = {
  SessionStart: 'Session start', UserPromptSubmit: 'With your message', PreToolUse: 'Before', PostToolUse: 'After', Stop: 'End of turn'
};
// The fold's rows, made once per version of the question: the same object again leaves what is open in it alone.
const hookRows = new WeakMap();
// What a click on each trigger runs: the popup opened at its block.
const openers = new WeakMap();
// The same openers by section and block, so a live update can open the popup it carries again.
const reopeners = new Map();

// Opens the popup on the section's block once that section is drawn; false until then.
export function reopenDetails(id, kind) {
  const open = reopeners.get(`${kind}:${id}`);
  if (open) open();
  return Boolean(open);
}
// The trigger under the pointer, which ⌘ pressed there opens.
let hoveredTrigger = null;

function hookRow(section, hooks) {
  let row = hookRows.get(section.question);
  if (!row) {
    const items = hooks.map((hook, at) => {
      const moment = HOOK_MOMENTS[hook.event] || hook.event;
      const when = hook.event.endsWith('ToolUse') ? `${moment} ${hook.tool || 'a tool'}` : moment;
      return { id: `hook:${section.id}:${at}`, type: 'hook', title: `${when} · ${hook.text.split('\n', 1)[0]}`, output: hook.text };
    });
    row = { id: `hooks:${section.id}`, kind: 'activity', items };
    hookRows.set(section.question, row);
  }
  return row;
}

function makeTrigger(kind) {
  const trigger = make('button', `trigger ${kind}`);
  trigger.type = 'button';
  trigger.addEventListener('click', () => openers.get(trigger)?.());
  trigger.addEventListener('pointerenter', event => {
    hoveredTrigger = trigger;
    if (event.metaKey && !(shared.atEnd && resting(event)) && !detailsOpen()) openers.get(trigger)?.();
  });
  trigger.addEventListener('pointerleave', () => { if (hoveredTrigger === trigger) hoveredTrigger = null; });
  return trigger;
}

document.addEventListener('keydown', event => {
  if (event.key === 'Meta' && !event.repeat && hoveredTrigger?.isConnected && !detailsOpen()) openers.get(hoveredTrigger)?.();
}, true);

// The hooks that gave the agent some text for this question: their count on the right, what each one said once opened.
function hooksFold(section) {
  const hooks = section.question ? section.question.items.flatMap(item => item.hooks || []) : [];
  if (!hooks.length) return null;
  const key = `hooks:${section.id}`;
  let block = sectionNodes.get(key);
  if (!block) {
    block = make('details', 'hooks');
    block.append(make('summary'));
    sectionNodes.set(key, block);
  }
  workRows.set(block, [hookRow(section, hooks)]);
  if (block.open) openBody(block);
  return { block, words: counted(hooks.length, 'hook', 'hooks') };
}

// The turn's thoughts: while it runs only the current one shows in the chat, once answered none (17/12: "only show
// the current thought"); the popup shows them all.
function thoughtsFold(section, nodes, collapsed) {
  if (!nodes.length) return null;
  const key = `thoughts:${section.id}`;
  let block = sectionNodes.get(key);
  if (!block) {
    block = make('div', 'thoughts');
    sectionNodes.set(key, block);
  }
  const folding = collapsed && !block.classList.contains('collapsed') && block.isConnected && !document.hidden && !reducedMotion.matches;
  const from = folding ? block.getBoundingClientRect().height : 0;
  block.classList.toggle('collapsed', collapsed);
  // The answer arriving folds the current thought away smoothly, where it stands.
  if (folding) {
    block.classList.add('folding');
    block.animate({ height: [`${from}px`, '0px'], opacity: [1, 0] }, { duration: WORK_GLIDE_MS, easing: GLIDE_EASING }).onfinish = () => block.classList.remove('folding');
  }
  // While the turn runs, its current thought shows without opening: the count names only what opening adds.
  const hidden = collapsed ? nodes.length : nodes.length - 1;
  return { block, nodes, words: hidden ? counted(nodes.length, 'thought', 'thoughts') : '' };
}

function keep(kept, key, create) {
  kept.add(key);
  if (!sectionNodes.has(key)) sectionNodes.set(key, create());
  return sectionNodes.get(key);
}

const questionLine = section => {
  const item = section.question?.items[0];
  const text = item?.content?.find(part => part.type === 'text')?.text ?? item?.text ?? '';
  return text.split('\n').find(line => line.trim())?.trim() || 'This turn';
};

// One line per section: its triggers, and the current thought while the turn runs. Its actions are counted in the
// status line while it runs; they come here once it ends.
export function countsLine(section, part, working, kept, thoughts, collapsed) {
  const thinking = thoughtsFold(section, thoughts, collapsed);
  if (thinking) kept.add(`thoughts:${section.id}`);
  const actions = part.trail.length && !working ? workBlock(`work:${section.id}`, part.trail, 'trail', turnSeconds(section.rows)) : null;
  if (actions) kept.add(`work:${section.id}`);
  const hooks = hooksFold(section);
  if (hooks) kept.add(`hooks:${section.id}`);
  // While the turn runs the line holds its place even empty, so a hook or a thought arriving never pushes the answer down.
  if (!thinking && !actions && !hooks && !working) return null;
  const line = keep(kept, `counts:${section.id}`, () => make('div', 'counts'));
  line.classList.toggle('working', working);
  const row = keep(kept, `triggers:${section.id}`, () => make('div', 'triggers'));
  const groups = [
    { kind: 'thoughts', words: thinking?.words, nodes: thinking?.nodes },
    { kind: 'actions', words: actions?.querySelector('.count').textContent, nodes: [actions] },
    { kind: 'hooks', words: hooks?.words, nodes: [hooks?.block] },
  ].filter(group => group.words);
  // Shut, each fold goes back: the thoughts to the chat, the actions and hooks out of the page.
  const restore = () => {
    if (thinking) place(thinking.block, thinking.nodes);
    for (const fold of [actions, hooks?.block]) if (fold) fold.open = false;
  };
  const inPopup = refreshDetails(section.id, groups, restore);
  if (thinking && !(inPopup && thinking.words)) place(thinking.block, thinking.nodes);
  place(row, groups.map(({ kind, words }) => {
    const trigger = keep(kept, `trigger:${kind}:${section.id}`, () => makeTrigger(kind));
    if (trigger.textContent !== words) trigger.textContent = words;
    const opener = () => openDetails(section.id, questionLine(section), groups, kind, restore);
    openers.set(trigger, opener);
    reopeners.set(`${kind}:${section.id}`, opener);
    return trigger;
  }));
  place(line, [row, thinking?.block].filter(Boolean));
  return line;
}

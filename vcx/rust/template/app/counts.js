// The line between a question and its answer: a dot and a count for each of the turn's thoughts, actions and hooks,
// side by side (17/12: "put thoughts and actions on the same row"). A click on one, or the pointer on it with ⌘ held,
// opens what it counts under the line, growing upward so the answer under it stays where it is.

import { $, make } from '../dom.js';
import { reducedMotion, transcript } from './page.js';
import { openBody } from './actions.js';
import { counted, resting, turnSeconds, workBlock } from './work.js';
import { place } from './sections.js';
import { GLIDE_EASING, sectionNodes, shared, workRows, WORK_GLIDE_MS } from './state.js';

const HOOK_MOMENTS = {
  SessionStart: 'Session start', UserPromptSubmit: 'With your message', PreToolUse: 'Before', PostToolUse: 'After', Stop: 'End of turn'
};
// The fold's rows, made once per version of the question: the same object again leaves what is open in it alone.
const hookRows = new WeakMap();
// What each trigger opens: `{ body, isOpen, setOpen }`.
const targets = new WeakMap();
// The trigger under the pointer, which ⌘ pressed there opens, and the count line the pointer is in, which Escape shuts.
let hoveredTrigger = null;
let pointedLine = null;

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

const detailsTarget = details => ({
  body: details,
  isOpen: () => details.classList.contains('opened'),
  setOpen: open => {
    if (open) openBody(details);
    details.open = open;
  },
});

// Opens or shuts a body smoothly; `anchored`, the line's bottom stays put on screen, so it grows upward.
function glideUp(target, open, anchored = true) {
  const { body, setOpen } = target;
  const line = body.parentElement;
  const bottom = line?.getBoundingClientRect().bottom ?? 0;
  const keep = () => { if (anchored && line?.isConnected) transcript.scrollTop += line.getBoundingClientRect().bottom - bottom; };
  body.getAnimations().forEach(motion => motion.cancel());
  body.classList.toggle('opened', open);
  if (reducedMotion.matches || !body.isConnected || document.hidden) {
    body.classList.remove('gliding');
    setOpen(open);
    return keep();
  }
  const from = body.getBoundingClientRect().height;
  body.classList.add('gliding');
  setOpen(open);
  const to = body.getBoundingClientRect().height;
  setOpen(true);
  const timing = { duration: WORK_GLIDE_MS, easing: GLIDE_EASING };
  if (body.tagName === 'DETAILS') for (const child of [...body.children].slice(1)) child.animate({ opacity: open ? [0, 1] : [1, 0] }, timing);
  const motion = body.animate({ height: [`${from}px`, `${to}px`], overflow: ['hidden', 'hidden'] }, timing);
  let frame = requestAnimationFrame(function follow() {
    keep();
    frame = requestAnimationFrame(follow);
  });
  motion.onfinish = () => {
    cancelAnimationFrame(frame);
    body.classList.remove('gliding');
    setOpen(open);
    keep();
  };
}

function preview(trigger) {
  const target = targets.get(trigger);
  if (!target || target.isOpen()) return;
  target.body.dataset.hovered = 'true';
  glideUp(target, true);
}

function shutPreviews(line) {
  for (const trigger of line.querySelectorAll('.trigger')) {
    const target = targets.get(trigger);
    if (target?.body.dataset.hovered !== 'true') continue;
    delete target.body.dataset.hovered;
    glideUp(target, false);
  }
}

function makeTrigger(kind) {
  const trigger = make('button', `trigger ${kind}`);
  trigger.type = 'button';
  trigger.addEventListener('click', () => {
    const target = targets.get(trigger);
    if (!target) return;
    // Opened by ⌘ and the pointer, a click keeps it open.
    if (target.body.dataset.hovered === 'true') return void delete target.body.dataset.hovered;
    glideUp(target, !target.isOpen());
  });
  trigger.addEventListener('pointerenter', event => {
    hoveredTrigger = trigger;
    if (event.metaKey && !(shared.atEnd && resting(event))) preview(trigger);
  });
  trigger.addEventListener('pointerleave', () => { if (hoveredTrigger === trigger) hoveredTrigger = null; });
  return trigger;
}

document.addEventListener('keydown', event => {
  if (event.key === 'Meta' && !event.repeat && hoveredTrigger?.isConnected) preview(hoveredTrigger);
}, true);

document.addEventListener('keydown', event => {
  if (event.defaultPrevented || !window.vcxKeys.is(event, 'close') || !$('preview').hidden || !pointedLine?.isConnected) return;
  const open = [...pointedLine.querySelectorAll('.trigger')].map(trigger => targets.get(trigger)).filter(target => target?.isOpen());
  if (!open.length) return;
  // Its own Escape: the turn goes on.
  event.preventDefault();
  for (const target of open) {
    delete target.body.dataset.hovered;
    glideUp(target, false);
  }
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

// The turn's thoughts: while it runs only the current one shows, once answered none; opened, all of them (17/12:
// "only show the current thought, if hovered, push up the chat to display the previous thoughts").
function thoughtsFold(section, nodes, collapsed) {
  if (!nodes.length) return null;
  const key = `thoughts:${section.id}`;
  let block = sectionNodes.get(key);
  if (!block) {
    block = make('div', 'thoughts');
    sectionNodes.set(key, block);
  }
  const target = { body: block, isOpen: () => block.classList.contains('opened'), setOpen: open => block.classList.toggle('shown', open) };
  const folding = collapsed && !block.classList.contains('collapsed') && block.isConnected && !document.hidden && !reducedMotion.matches && !target.isOpen();
  const from = folding ? block.getBoundingClientRect().height : 0;
  block.classList.toggle('collapsed', collapsed);
  // The answer arriving folds the current thought away smoothly, where it stands.
  if (folding) {
    block.classList.add('folding');
    block.animate({ height: [`${from}px`, '0px'], opacity: [1, 0] }, { duration: WORK_GLIDE_MS, easing: GLIDE_EASING }).onfinish = () => block.classList.remove('folding');
  }
  place(block, nodes);
  // While the turn runs, its current thought shows without opening: the count names only what opening adds.
  const hidden = collapsed ? nodes.length : nodes.length - 1;
  return hidden ? { block, target, words: counted(nodes.length, 'thought', 'thoughts') } : { block, target: null, words: '' };
}

function keep(kept, key, create) {
  kept.add(key);
  if (!sectionNodes.has(key)) sectionNodes.set(key, create());
  return sectionNodes.get(key);
}

// One line per section: its triggers, then what each opens. While the turn runs, its actions are counted in the
// status line; they come here once it ends.
export function countsLine(section, part, working, kept, thoughts, collapsed) {
  const thinking = thoughtsFold(section, thoughts, collapsed);
  if (thinking) kept.add(`thoughts:${section.id}`);
  const actions = part.trail.length && !working ? workBlock(`work:${section.id}`, part.trail, 'trail', turnSeconds(section.rows)) : null;
  if (actions) kept.add(`work:${section.id}`);
  const hooks = hooksFold(section);
  if (hooks) kept.add(`hooks:${section.id}`);
  if (!thinking && !actions && !hooks) return null;
  const line = keep(kept, `counts:${section.id}`, () => {
    const made = make('div', 'counts');
    made.addEventListener('pointerenter', () => { pointedLine = made; });
    made.addEventListener('pointerleave', () => {
      if (pointedLine === made) pointedLine = null;
      shutPreviews(made);
    });
    return made;
  });
  const row = keep(kept, `triggers:${section.id}`, () => make('div', 'triggers'));
  const shown = [
    ['thoughts', thinking?.words, thinking?.target],
    ['actions', actions?.querySelector('.count').textContent, actions && detailsTarget(actions)],
    ['hooks', hooks?.words, hooks && detailsTarget(hooks.block)],
  ].filter(([, words, target]) => words && target).map(([kind, words, target]) => {
    const trigger = keep(kept, `trigger:${kind}:${section.id}`, () => makeTrigger(kind));
    if (trigger.textContent !== words) trigger.textContent = words;
    targets.set(trigger, target);
    return trigger;
  });
  place(row, shown);
  place(line, [row, thinking?.block, actions, hooks?.block].filter(Boolean));
  return line;
}

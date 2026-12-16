// A turn's work under its count line: the actions and hooks, opened by a rest of the pointer.

import { $, make } from '../dom.js';
import { reducedMotion, transcript } from './page.js';
import { fold, glide, growDown } from './folds.js';
import { nameLabel, providerName } from './answers.js';
import { openBody } from './actions.js';
import { place, steeredReply } from './sections.js';
import { closePreview } from './pictures.js';
import { SECONDS_PER_MINUTE, sectionNodes, shared, workRows } from './state.js';

const REVEAL_MS = 300;

function counted(count, one, many) {
  return count ? `${count} ${count === 1 ? one : many}` : '';
}

function spokenSeconds(seconds) {
  const whole = Math.round(seconds);
  if (whole < SECONDS_PER_MINUTE) return `${whole}s`;
  return `${Math.floor(whole / SECONDS_PER_MINUTE)}m ${String(whole % SECONDS_PER_MINUTE).padStart(2, '0')}s`;
}

// How long the section's prompt took to answer, stamped by the worker on the answer that ended the turn.
function turnSeconds(sectionRows) {
  let found;
  for (const row of sectionRows) for (const item of row.items) if (typeof item.turnSeconds === 'number') found = item.turnSeconds;
  return found;
}

// One fold for a section's actions or sent messages.
export function workBlock(key, blockRows, className, seconds) {
  const actions = blockRows.filter(row => row.kind !== 'peer' && row.kind !== 'assistant').reduce((sum, row) => sum + row.items.length, 0);
  const sent = blockRows.filter(row => row.kind === 'peer').length;
  let block = sectionNodes.get(key);
  if (!block) {
    const arrow = className === 'sent' ? [make('span', 'chevron')] : [];
    block = fold(key, `work ${className}`, ...arrow, make('span', shared.entering ? 'count enter' : 'count'));
    block.dataset.work = key;
    block.addEventListener('pointerenter', () => { pointedWork = block; });
    block.addEventListener('pointerleave', () => { if (pointedWork === block) pointedWork = null; });
    hoverOpens(block);
    sectionNodes.set(key, block);
  }
  const count = block.querySelector('.count');
  const took = seconds === undefined || !actions ? '' : ` in ${spokenSeconds(seconds)}`;
  const words = [counted(actions, 'action', 'actions') + took, counted(sent, 'message sent', 'messages sent')].filter(Boolean).join(' · ');
  // Rewriting an unchanged count would lay out every section again on each streamed patch.
  if (count.textContent !== words) count.textContent = words;
  workRows.set(block, blockRows);
  // Shut, its actions are not drawn (a gliding block is still open until its glide ends); its sent messages, one
  // short line each, always are.
  if (className === 'sent' || block.open || block.classList.contains('opened') || block.classList.contains('gliding')) openBody(block);
  else place(block, [block.firstElementChild]);
  return block;
}

const HOOK_MOMENTS = {
  SessionStart: 'Session start', UserPromptSubmit: 'With your message', PreToolUse: 'Before', PostToolUse: 'After', Stop: 'End of turn'
};
// The fold's rows, made once per version of the question: the same object again leaves what is open in it alone.
const hookRows = new WeakMap();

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

// The hooks that gave the agent some text for this question: a small count under it, what each one said once opened.
function hooksBlock(section) {
  const hooks = section.question ? section.question.items.flatMap(item => item.hooks || []) : [];
  if (!hooks.length) return null;
  const key = `hooks:${section.id}`;
  let block = sectionNodes.get(key);
  if (!block) {
    block = fold(key, 'hooks', make('span', 'count'));
    sectionNodes.set(key, block);
  }
  const count = block.querySelector('.count');
  const words = counted(hooks.length, 'hook', 'hooks');
  if (count.textContent !== words) count.textContent = words;
  workRows.set(block, [hookRow(section, hooks)]);
  if (block.open) openBody(block);
  return block;
}

// The line between a question and its answer: who answers (`named`, the answer right under it), then its actions, and
// the hooks on the right. While the turn runs, the status line holds its thought and count: the actions come once it
// ends, beside the name.
export function countsLine(section, part, working, kept, named) {
  const keep = (key, create) => {
    kept.add(key);
    if (!sectionNodes.has(key)) sectionNodes.set(key, create());
    return sectionNodes.get(key);
  };
  // A finished turn keeps its step notes among its actions, each after the commands that led to it (16/12).
  const reply = steeredReply(part, section);
  const trail = section.rows.filter(row => part.trail.includes(row) ||
    (row.kind === 'assistant' && row !== part.last && row !== reply && row.items.some(item => item.thought)));
  const actions = part.trail.length && !working ? workBlock(`work:${section.id}`, trail, 'trail', turnSeconds(section.rows)) : null;
  const hooks = hooksBlock(section);
  if (actions) kept.add(`work:${section.id}`);
  if (hooks) kept.add(`hooks:${section.id}`);
  let name = null;
  if (named) {
    const provider = providerName(named.items[0]);
    name = keep(`name:${section.id}`, () => nameLabel(provider));
    if (name.lastChild.textContent !== provider) name.lastChild.textContent = provider;
  }
  if (actions) place(actions.firstElementChild, [name, actions.querySelector('.count')].filter(Boolean));
  const blocks = [actions || name, hooks].filter(Boolean);
  if (!blocks.length) return null;
  const line = keep(`counts:${section.id}`, () => make('div', 'counts'));
  place(line, blocks);
  return line;
}

// WebKit replays the pointer's last move after every scroll: a hover that comes with no move of its own is the
// transcript sliding under a pointer at rest, as when it follows a streaming answer, not the reader pointing.
let pointer = null;
document.addEventListener('pointermove', event => { pointer = [event.clientX, event.clientY]; }, true);
const resting = event => pointer !== null && pointer[0] === event.clientX && pointer[1] === event.clientY;

let hoveredWork = null;
// The work block under the pointer, which Escape shuts.
let pointedWork = null;

function previewWork(block) {
  if (block.classList.contains('opened')) return;
  block.dataset.hovered = 'true';
  growDown();
  glide(block, true);
}

document.addEventListener('keydown', event => {
  if (event.key === 'Meta' && !event.repeat && hoveredWork?.isConnected) previewWork(hoveredWork);
}, true);

function hoverOpens(block) {
  const commandHover = block.classList.contains('trail');
  const trigger = block.firstElementChild.firstElementChild;
  trigger.addEventListener('pointerenter', event => {
    if (commandHover) {
      hoveredWork = block;
      if (!event.metaKey) return;
    }
    if (!(shared.atEnd && resting(event))) previewWork(block);
  });
  trigger.addEventListener('pointerleave', () => {
    if (hoveredWork === block) hoveredWork = null;
  });
  block.addEventListener('pointerleave', event => {
    if (block.dataset.hovered !== 'true') return;
    delete block.dataset.hovered;
    // Left by the answer streaming past the pointer: rising to its section would drop the end being followed.
    if (shared.atEnd && resting(event)) return glide(block, false);
    // Scrolled inside it, the transcript rises to its section's top first, then it shuts: shut at once, the view
    // went blank under that offset until the scroll caught up.
    const section = block.closest('.turn') || block;
    const above = section.getBoundingClientRect().top - transcript.getBoundingClientRect().top - parseFloat(getComputedStyle(transcript).paddingTop);
    if (block.getBoundingClientRect().top >= transcript.getBoundingClientRect().top) return glide(block, false);
    shared.readerAt = performance.now();
    if (reducedMotion.matches) {
      transcript.scrollTop += above;
      return glide(block, false);
    }
    transcript.scrollTo({ top: transcript.scrollTop + above, behavior: 'smooth' });
    setTimeout(() => { if (block.dataset.hovered !== 'true') glide(block, false); }, REVEAL_MS);
  });
}

document.addEventListener('keydown', event => {
  if (!window.vcxKeys.is(event, 'close')) return;
  const hovered = pointedWork?.isConnected && pointedWork.classList.contains('opened') ? pointedWork : null;
  if (!$('preview').hidden) {
    event.preventDefault();
    closePreview();
  } else if (hovered) {
    // Its own Escape: the turn goes on.
    event.preventDefault();
    delete hovered.dataset.hovered;
    glide(hovered, false);
  }
}, true);

// Only the turns near the screen are drawn; the others hold their height.

import { list, transcript } from './page.js';
import { questionText } from './prompts.js';
import { busyAt, ended, parts, place, sectionChildren, sectionNode, sections, spokenRows } from './sections.js';
import { measureQuestions } from './pinned.js';
import { data, drawnFrom, FOLDED_QUESTION_LINES, live, rows, sectionNodes, shared, turnRows } from './state.js';

// A table column too wide for the room shares it with the other long ones, never narrower than this.
const TABLE_COLUMN_FLOOR_PX = 320;
// Only the sections near the view are drawn, as rows cost the window's WebKit process memory (a session reaches
// 1,700 rows and megabytes of tool output): those within this many screens of the view are drawn, and a drawn one
// stays until it is this many screens away, so a small scroll back and forth draws nothing again.
const DRAW_SCREENS = 1;
const KEEP_SCREENS = 2;
// A transcript not laid out yet counts as this tall, so the end is still drawn.
const MIN_SCREEN_PX = 600;
// Drawing a section can show that its neighbours were guessed wrong: the window is measured again at most this often.
const SLIDE_PASSES = 6;
// A section never drawn holds a height guessed from its text, so the scroll bar stays close to the truth.
const GUESS_ROW_PX = 52;
const GUESS_LINE_PX = 22;
const GUESS_LINE_CHARACTERS = 95;
// About this share of an answer's HTML is its text, the rest its tags.
const GUESS_HTML_TEXT_SHARE = 0.6;
// The sections in reading order, the index of each, and those drawn.
export let sectionList = [];
const sectionIndex = new Map();

function guess(section) {
  const part = parts(section.rows);
  const shown = [...part.debates, ...part.notices, ...part.answered, ...spokenRows(part, section)];
  let lines = 0;
  if (section.question) {
    const text = section.question.items.map(item => item.content ? questionText(item) : item.text || '').join('');
    lines += Math.min(FOLDED_QUESTION_LINES, Math.ceil(text.length / GUESS_LINE_CHARACTERS));
  }
  for (const row of shown) {
    const characters = row.items.reduce((sum, item) => sum + (item.html || item.text || '').length, 0);
    lines += Math.ceil(characters * GUESS_HTML_TEXT_SHARE / GUESS_LINE_CHARACTERS);
  }
  const blocks = (section.question ? 1 : 0) + shown.length + (part.trail.length ? 1 : 0) + (part.sent.length ? 1 : 0);
  return blocks * GUESS_ROW_PX + lines * GUESS_LINE_PX;
}

// A section not drawn is an empty box of its last drawn height, or of a guess when it was never drawn.
function hold(node, px) {
  const height = `${px}px`;
  if (node.held === height) return;
  node.held = height;
  node.style.height = height;
}

function fill(at, kept = new Set()) {
  const section = sectionList[at];
  const node = sectionNode(section.id);
  if (node.held) {
    node.held = '';
    node.style.removeProperty('height');
  }
  place(node, sectionChildren(section, busyAt(at), kept));
}

function release(id, height) {
  const node = sectionNodes.get(id);
  node.measured = height;
  node.replaceChildren();
  hold(node, height);
  sectionNodes.delete(`counts:${id}`);
  sectionNodes.delete(`name:${id}`);
  sectionNodes.delete(`hooks:${id}`);
  sectionNodes.delete(`work:${id}`);
  sectionNodes.delete(`sent:${id}`);
  live.delete(id);
}

// The first and last index of the sections whose box meets [from, to] in the viewport: they stand in reading
// order, so each end is found by halving.
function meeting(from, to) {
  const box = at => sectionNodes.get(sectionList[at].id).getBoundingClientRect();
  let low = 0, high = sectionList.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (box(middle).bottom < from) low = middle + 1;
    else high = middle;
  }
  const first = low;
  high = sectionList.length;
  while (low < high) {
    const middle = (low + high) >> 1;
    if (box(middle).top <= to) low = middle + 1;
    else high = middle;
  }
  return [first, low - 1];
}

// Draws the sections near the view and empties those far from it. Held at the end, the window is the end;
// otherwise the first section in view keeps its place on screen as the ones above it change height.
function slide(pinned) {
  let changed = false;
  for (let pass = 0; pass < SLIDE_PASSES && sectionList.length; pass++) {
    const screen = Math.max(transcript.clientHeight, MIN_SCREEN_PX);
    const view = transcript.getBoundingClientRect();
    const bottom = pinned ? list.getBoundingClientRect().bottom : view.bottom;
    const top = pinned ? bottom - screen : view.top;
    const [first, last] = meeting(top - screen * DRAW_SCREENS, bottom + screen * DRAW_SCREENS);
    const [keepFirst, keepLast] = meeting(top - screen * KEEP_SCREENS, bottom + screen * KEEP_SCREENS);
    const drops = [...live].filter(id => sectionIndex.get(id) < keepFirst || sectionIndex.get(id) > keepLast);
    const adds = [];
    for (let at = first; at <= last; at++) if (!live.has(sectionList[at].id)) adds.push(at);
    if (!adds.length && !drops.length) break;
    changed = true;
    // A section still held at a guessed height grows or shrinks once drawn, moving what is read under it: the
    // anchor is the first section in view that is already drawn, else the top one.
    const [seenFirst, seenLast] = meeting(top, bottom);
    let anchorAt = pinned ? -1 : seenFirst;
    for (let at = seenFirst; !pinned && at <= seenLast; at++) if (live.has(sectionList[at].id)) { anchorAt = at; break; }
    const anchor = anchorAt >= 0 && anchorAt < sectionList.length ? sectionNodes.get(sectionList[anchorAt].id) : null;
    const anchorTop = anchor ? anchor.getBoundingClientRect().top : 0;
    const heights = drops.map(id => sectionNodes.get(id).getBoundingClientRect().height);
    drops.forEach((id, index) => release(id, heights[index]));
    for (const at of adds) {
      live.add(sectionList[at].id);
      fill(at);
    }
    settle();
    if (anchor) transcript.scrollTop += anchor.getBoundingClientRect().top - anchorTop;
  }
  return changed;
}

// Nodes no longer on the page are let go: a section emptied, a work block shut.
function collect() {
  for (const [id, node] of rows) {
    if (node.isConnected) continue;
    rows.delete(id);
    drawnFrom.delete(id);
  }
}

// The window follows the reader's scroll: find.js searches again what came into view.
export function slideNow(pinned = false) {
  if (!slide(pinned)) return;
  collect();
  if (window.vcxFind) vcxFind.refresh();
}

export function arrange() {
  // Newest first for the status line. A message sent mid-turn opens a section but keeps the same turn.
  turnRows.clear();
  if (shared.meta.busy) {
    for (let at = shared.ids.length - 1; at >= 0; at--) {
      const row = data.get(shared.ids[at]);
      if (!row || ended(row)) break;
      turnRows.add(row);
    }
  }
  sectionList = sections();
  sectionIndex.clear();
  const kept = new Set();
  const nodes = sectionList.map((section, index) => {
    const node = sectionNode(section.id);
    sectionIndex.set(section.id, index);
    kept.add(section.id);
    // A question with no answer yet sits close above the next one.
    node.classList.toggle('unanswered', section.rows.length === 0 && index !== sectionList.length - 1);
    if (live.has(section.id)) fill(index, kept);
    else hold(node, node.measured ?? guess(section));
    return node;
  });
  for (const id of [...live]) if (!sectionIndex.has(id)) live.delete(id);
  for (const key of [...sectionNodes.keys()]) if (!kept.has(key)) sectionNodes.delete(key);
  place(list, nodes);
  slide(shared.pinning);
  collect();
}

export function settle() {
  for (const card of list.querySelectorAll('.prose .table:not([data-fitted])')) fitTable(card);
  measureQuestions();
}

// Laid out at its natural width first: when that is wider than the room, its long columns keep at least the floor,
// its short ones their whole width (else "Severity" wraps a letter a line), and the card scrolls sideways.
function fitTable(card) {
  card.dataset.fitted = 'true';
  const table = card.querySelector('table');
  const head = table && table.rows[0];
  if (!head) return;
  table.classList.add('measuring');
  const natural = [...head.cells].map(cell => cell.getBoundingClientRect().width);
  table.classList.remove('measuring');
  if (natural.reduce((sum, width) => sum + width, 0) <= card.clientWidth) return;
  [...head.cells].forEach((cell, index) => {
    cell.style.minWidth = `${Math.min(natural[index], TABLE_COLUMN_FLOOR_PX)}px`;
  });
}

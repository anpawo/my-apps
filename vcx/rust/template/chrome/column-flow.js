// The rows flow like text when the Sessions block (wide-sessions.js) changes its columns. Open: the rows that change
// column slide out through the bottom of the first one, then come in from the top of theirs. Closed: they go back out
// through the top, and come in from the bottom of the list.

import { $, make } from '../dom.js';

const LEAVE_MS = 240;
const LEAVE_EASING = 'cubic-bezier(.45, 0, .9, .6)';
const ENTER_MS = 350;
const ENTER_EASING = 'cubic-bezier(.2, .75, .25, 1)';
// The rows are still on their way out when the first ones come in.
const ENTER_AFTER_MS = 130;
const STAGGER_MS = 45;
// However many columns, the last one starts this long after the first at most.
const STAGGERS_MS = 180;
// Lets a card's shadow and focus ring out of the clip, on each side.
const BLEED_PX = 10;
let running = null;

export const flowing = () => Boolean(running);

const still = () => document.hidden || matchMedia('(prefers-reduced-motion: reduce)').matches;

// Every row where it stands on screen now: its key, its column and its box.
export function readRows() {
  if (still()) return null;
  const bar = $('tasks').querySelector('.bar'), columns = [...bar.querySelectorAll('.bar-column')];
  return [...bar.querySelectorAll('.bar-head, .bar-sub, .card')].map(node => {
    const project = node.closest('.bar-group').querySelector('.bar-head')?.textContent ?? '';
    const key = node.dataset.id ?? JSON.stringify([project, node.matches('.bar-sub') ? node.textContent : null]);
    return { node, key, column: Math.max(0, columns.indexOf(node.closest('.bar-column'))), box: node.getBoundingClientRect() };
  });
}

function stopFlow() {
  const flow = running;
  running = null;
  if (!flow) return;
  for (const motion of flow.motions) motion.cancel();
  flow.leaving.remove();
  flow.bar.style.removeProperty('clip-path');
}

const byKey = rows => new Map(rows.toReversed().map(row => [row.key, row]));
const slide = (from, to) => [{ transform: `translateY(${from}px)` }, { transform: `translateY(${to}px)` }];

// From the rows `before` the redraw to those drawn now. Called with the block at its final size, before it moves.
export function flowRows(before, open) {
  stopFlow();
  if (!before || still()) return;
  const panel = $('session'), tasks = $('tasks'), bar = tasks.querySelector('.bar'), after = readRows();
  const frame = panel.getBoundingClientRect(), list = tasks.getBoundingClientRect();
  const top = Math.max(list.top, tasks.querySelector('header').getBoundingClientRect().bottom), bottom = list.bottom;
  const left = frame.left + panel.clientLeft;
  const leaving = make('div', 'bar-leaving');
  leaving.inert = true;
  Object.assign(leaving.style, { top: `${top - frame.top - panel.clientTop}px`, height: `${bottom - top}px` });
  const motions = [];
  const move = (node, frames, duration, easing, delay = 0) => motions.push(node.animate(frames, { duration, easing, delay, fill: 'both' }));
  const leave = ({ node, box }, frames, delay = 0, duration = LEAVE_MS, easing = LEAVE_EASING) => {
    node.dataset.ghost = '';
    Object.assign(node.style, { position: 'absolute', margin: 0, boxSizing: 'border-box', top: `${box.top - top}px`, left: `${box.left - left}px`, width: `${box.width}px`, height: `${box.height}px` });
    leaving.append(node);
    move(node, frames, duration, easing, delay);
  };
  // How far a column goes to be out of sight through the top, or a list's end through the bottom.
  const above = rows => Math.max(...rows.map(row => row.box.bottom)) - top + BLEED_PX;
  const below = rows => Math.max(0, bottom - Math.min(...rows.map(row => row.box.top)));
  const columnsOf = rows => [...Map.groupBy(rows.filter(row => row.column), row => row.column).values()];
  const old = byKey(before.filter(row => !row.column)), first = after.filter(row => !row.column), kept = byKey(first);

  const moved = [], fresh = first.filter(row => !old.has(row.key));
  for (const { key, node, box } of first) if (old.has(key)) move(node, slide(old.get(key).box.top - box.top, 0), ENTER_MS, ENTER_EASING);
  for (const row of old.values()) if (!kept.has(row.key)) moved.push(row);
  const columns = columnsOf(open ? after : before.filter(row => row.box.top < bottom));
  const stagger = Math.min(STAGGER_MS, STAGGERS_MS / columns.length);
  if (open) {
    // A list scrolled down scrolls back to its top: the rows leaving go along with those that stay, and out.
    const scrolled = Math.max(0, ...first.filter(row => old.has(row.key)).map(row => row.box.top - old.get(row.key).box.top));
    for (const row of moved) leave(row, slide(0, Math.max(scrolled, below(moved))), 0, ENTER_MS, ENTER_EASING);
    for (const { node } of fresh) move(node, [{ opacity: 0 }, { opacity: 1 }], ENTER_MS, ENTER_EASING, ENTER_AFTER_MS);
    columns.forEach((rows, at) => move(rows[0].node.closest('.bar-column'), slide(-above(rows), 0), ENTER_MS, ENTER_EASING, ENTER_AFTER_MS + at * stagger));
  } else {
    for (const row of moved) leave(row, [{ opacity: 1 }, { opacity: 0 }]);
    // The last column first: the block closes over it.
    columns.toReversed().forEach((rows, at) => rows.forEach(row => leave(row, slide(0, -above(rows)), at * stagger)));
    for (const { node } of fresh) move(node, slide(below(fresh), 0), ENTER_MS, ENTER_EASING, ENTER_AFTER_MS);
  }
  tasks.append(leaving);
  // Under the title, never over it.
  bar.style.clipPath = `inset(${top - bar.getBoundingClientRect().top}px -${BLEED_PX}px -100vh)`;
  const flow = running = { motions, leaving, bar };
  Promise.allSettled(motions.map(motion => motion.finished)).then(() => running === flow && stopFlow());
}

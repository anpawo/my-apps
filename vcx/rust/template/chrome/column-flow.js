// The rows when the Sessions block (wide-sessions.js) opens or closes: those in sight both before and after move by the
// little they need, the others fade where they stand.

import { $, make } from '../dom.js';

const MOVE_MS = 220;
const FADE_IN_MS = 200;
const FADE_OUT_MS = 110;
const EASING = 'cubic-bezier(.2, .75, .25, 1)';
let running = null;

export const flowing = () => Boolean(running);

// How much of `box` the list shows, 0 to 1.
export function seenShare(box) {
  const list = $('tasks').getBoundingClientRect();
  return Math.max(0, Math.min(box.bottom, list.bottom) - Math.max(box.top, list.top)) / box.height;
}

// Every row where it stands on screen now: its key, its column and its box.
export function readRows() {
  const bar = $('tasks').querySelector('.bar'), columns = [...bar.querySelectorAll('.bar-column')];
  return [...bar.querySelectorAll('.bar-head, .bar-sub, .card')].map(node => {
    const project = node.closest('.bar-group').querySelector('.bar-head')?.textContent ?? '';
    const key = node.dataset.id ?? JSON.stringify([project, node.matches('.bar-sub') ? node.textContent : null]);
    const box = node.getBoundingClientRect();
    return { node, key, column: Math.max(0, columns.indexOf(node.closest('.bar-column'))), box, shown: seenShare(box) > 0 };
  });
}

function stopFlow() {
  const flow = running;
  running = null;
  if (!flow) return;
  for (const motion of flow.motions) motion.cancel();
  flow.leaving.remove();
}

// The first column's row for each key, the only one a row in the narrow list can be the same as.
const firstColumn = rows => new Map(rows.filter(row => !row.column).toReversed().map(row => [row.key, row]));

// From the rows `before` the redraw to those drawn now. Called with the block at its final size, before it moves.
export function fadeRows(before) {
  stopFlow();
  if (document.hidden || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const panel = $('session'), tasks = $('tasks'), after = readRows();
  const frame = panel.getBoundingClientRect(), list = tasks.getBoundingClientRect();
  const left = frame.left + panel.clientLeft;
  const leaving = make('div', 'bar-leaving');
  leaving.inert = true;
  Object.assign(leaving.style, { top: `${list.top - frame.top - panel.clientTop}px`, height: `${list.height}px` });
  const motions = [];
  const move = (node, frames, duration) => motions.push(node.animate(frames, { duration, easing: EASING, fill: 'both' }));
  const was = firstColumn(before), is = firstColumn(after);
  const stays = row => !row.column && [was, is].every(rows => rows.has(row.key) && rows.get(row.key).shown);
  for (const row of after) {
    if (stays(row)) move(row.node, [{ transform: `translateY(${was.get(row.key).box.top - row.box.top}px)` }, { transform: 'none' }], MOVE_MS);
    else if (row.shown) move(row.node, [{ opacity: 0 }, { opacity: 1 }], FADE_IN_MS);
  }
  for (const row of before) {
    if (stays(row) || !row.shown) continue;
    const { node, box } = row;
    node.dataset.ghost = '';
    Object.assign(node.style, { position: 'absolute', margin: 0, boxSizing: 'border-box', top: `${box.top - list.top}px`, left: `${box.left - left}px`, width: `${box.width}px`, height: `${box.height}px` });
    leaving.append(node);
    move(node, [{ opacity: 1 }, { opacity: 0 }], FADE_OUT_MS);
  }
  tasks.append(leaving);
  const flow = running = { motions, leaving };
  Promise.allSettled(motions.map(motion => motion.finished)).then(() => running === flow && stopFlow());
}

// ⌘⌥L: the Sessions block grows sideways over the window, its projects in as few columns as hold them, with the sessions of every desktop; a card
// brings its window up. It leaves its place in the left column while it is wide, so nothing else moves.

import { $, make } from '../dom.js';
import { flowRows, readRows } from './column-flow.js';
import { REDUCED_MOTION_MS, shown } from './state.js';

const GROW_MS = 280;
// Closing, it lets the columns' rows out before it shuts over them.
const CLOSE_AFTER_MS = 160;
const EASING = 'cubic-bezier(.16, 1, .3, 1)';
const COLUMN_PX = 220;
const COLUMN_GAP_PX = 14;
// The panel's side padding and borders.
const FRAME_PX = 22;
// How much taller the columns get at each try when the window has no room for all of them side by side.
const TALLER_BY_PX = 40;
const wide = { open: false, scroll: 0, motion: null };

export const sessionsWide = () => wide.open;

// Its place's height, which it keeps: it only grows sideways. Models under it is pushed to the bottom of the column.
function placeHeight() {
  const left = $('side-left');
  return $('models').offsetTop - (parseFloat(getComputedStyle(left).rowGap) || 0);
}

// What a column holds without scrolling.
function columnRoom(bar) {
  const tasks = $('tasks');
  const under = parseFloat(getComputedStyle(tasks).paddingBottom) || 0;
  return tasks.getBoundingClientRect().bottom - under - (bar.getBoundingClientRect().top + tasks.scrollTop);
}

// A group taller than a column goes on in the next one, under its name again.
function cut(section, room) {
  const rows = [...section.children].filter(node => !node.matches('.bar-head'));
  const boxes = rows.map(node => ({ node, top: node.offsetTop, bottom: node.offsetTop + node.offsetHeight }));
  const above = boxes[0].top - section.offsetTop;
  const pieces = [];
  for (const box of boxes) {
    const piece = pieces.at(-1);
    if (piece && above + box.bottom - piece[0].top <= room) piece.push(box);
    // A sub-project's name goes along with its first card.
    else pieces.push(piece?.length > 1 && piece.at(-1).node.matches('.bar-sub') ? [piece.pop(), box] : [box]);
  }
  return pieces.map(piece => ({ rows: piece.map(box => box.node), tall: above + piece.at(-1).bottom - piece[0].top }));
}

// Each piece in the first column with room left for it.
function firstFit(pieces, room, gap) {
  const columns = [];
  for (const piece of pieces) {
    const column = columns.find(each => each.tall + gap + piece.tall <= room);
    if (column) column.pieces.push(piece), column.tall += gap + piece.tall;
    else columns.push({ pieces: [piece], tall: piece.tall });
  }
  return columns.map(column => column.pieces);
}

// The same number of columns as `firstFit` needs at best, each piece in the shortest one with room for it.
function evenly(pieces, room, gap) {
  const tallestFirst = [...pieces].sort((a, b) => b.tall - a.tall);
  const fitted = [firstFit(pieces, room, gap), firstFit(tallestFirst, room, gap)].sort((a, b) => a.length - b.length)[0];
  const columns = fitted.map(() => ({ pieces: [], tall: -gap }));
  for (const piece of tallestFirst) {
    const column = columns.reduce((best, each) => (each.tall < best.tall ? each : best));
    if (column.tall + gap + piece.tall > room && column.pieces.length) return fitted;
    column.pieces.push(piece);
    column.tall += gap + piece.tall;
  }
  return columns.map(column => column.pieces);
}

// The groups already listed before the block opened stay in the first column, as many as it holds; the others get new
// columns, so nothing comes in over them.
function share(pieces, room, gap) {
  const first = [];
  const left = new Set();
  let tall = -gap;
  for (const piece of pieces.filter(each => each.stays)) {
    // The rest of a group cut in two never stands before its start.
    if (left.has(piece.section) || (first.length && tall + gap + piece.tall > room)) left.add(piece.section);
    else first.push(piece), tall += gap + piece.tall;
  }
  const columns = evenly(pieces.filter(piece => !first.includes(piece)), room, gap);
  for (const column of columns) column.sort((a, b) => a.at - b.at);
  // The rest of a group cut in two reads after its start, whatever stands above that rest.
  const place = column => Math.max(column[0].at, ...column.filter(piece => piece.rows).map(piece => piece.at));
  columns.sort((a, b) => place(a) - place(b));
  return first.length ? [first, ...columns] : columns;
}

// The groups drawn in `bar`, shared between as few columns as its place's height allows, each group whole. With more
// columns than the window is wide, they get taller and the block scrolls. `listed`: the groups the narrow list shows too.
export function drawColumns(bar, sections, listed) {
  $('session').style.height = `${placeHeight()}px`;
  const measured = make('div', 'bar-column');
  measured.append(...sections);
  bar.replaceChildren(measured);
  bar.style.width = `${COLUMN_PX}px`;
  const gap = parseFloat(getComputedStyle(measured).rowGap) || 0;
  const across = innerWidth - 2 * $('side-left').offsetLeft - FRAME_PX;
  const most = Math.max(1, Math.floor((across + COLUMN_GAP_PX) / (COLUMN_PX + COLUMN_GAP_PX)));
  const pack = room => share(sections.flatMap(section => (section.offsetHeight > room ? cut(section, room) : [{ tall: section.offsetHeight }])
    .map(piece => ({ ...piece, section, stays: most === 1 || listed.has(section) }))).map((piece, at) => ({ ...piece, at })), room, gap);
  let room = Math.max(TALLER_BY_PX, columnRoom(bar)), columns = pack(room);
  while (columns.length > most) columns = pack(room += TALLER_BY_PX);
  bar.replaceChildren(...columns.map(pieces => {
    const column = make('div', 'bar-column');
    column.append(...pieces.map(({ section, rows }) => {
      if (!rows) return section;
      const part = section.cloneNode(false), name = section.querySelector('.bar-head');
      if (name) part.append(name.cloneNode(true));
      part.append(...rows);
      return part;
    }));
    return column;
  }));
}

const sizeOf = node => ({ width: `${node.offsetWidth}px`, height: `${node.offsetHeight}px` });

// As wide as its columns, never less than its place.
export function fitWide() {
  if (!wide.open) return;
  const count = Math.max(1, $('tasks').querySelector('.bar').children.length);
  const width = Math.max($('side-left').clientWidth, count * COLUMN_PX + (count - 1) * COLUMN_GAP_PX + FRAME_PX);
  $('tasks').querySelector('.bar').style.width = `${width - FRAME_PX}px`;
  $('session').style.width = `${width}px`;
}

function play(from, to, delay, done) {
  wide.motion?.cancel();
  if (document.hidden) return done?.();
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const steps = calm ? [{ opacity: .4 }, { opacity: 1 }] : [from, to];
  const motion = $('session').animate(steps, calm ? { duration: REDUCED_MOTION_MS, easing: EASING } : { duration: GROW_MS, easing: EASING, delay, fill: 'backwards' });
  wide.motion = motion;
  motion.finished.then(() => done?.(), () => {});
}

export function showSessions(open, redraw) {
  if (open === wide.open) return;
  const panel = $('session'), tasks = $('tasks'), from = sizeOf(panel), rows = readRows();
  wide.motion?.cancel();
  delete panel.dataset.closing;
  if (open) wide.scroll = tasks.scrollTop;
  wide.open = open;
  panel.toggleAttribute('data-wide', open);
  shown.tasks = shown.taskPlaces = '';
  if (open) {
    redraw();
    fitWide();
    flowRows(rows, open);
    play(from, sizeOf(panel), 0);
    return;
  }
  const bar = tasks.querySelector('.bar');
  for (const node of [panel, bar]) node.style.removeProperty('width');
  panel.style.removeProperty('height');
  redraw();
  tasks.scrollTop = wide.scroll;
  const to = sizeOf(panel);
  // Over the window until it is back at its place's size.
  panel.dataset.closing = '';
  Object.assign(panel.style, to);
  // The rows keep their final width while the block shuts over them.
  bar.style.width = `${bar.offsetWidth}px`;
  flowRows(rows, open);
  play(from, to, CLOSE_AFTER_MS, () => {
    delete panel.dataset.closing;
    bar.style.removeProperty('width');
    panel.style.removeProperty('width');
    panel.style.removeProperty('height');
  });
}

export function wideSessions(redraw) {
  addEventListener('keydown', event => {
    const toggles = window.vcxKeys.is(event, 'sessions');
    if (!toggles && !(wide.open && window.vcxKeys.is(event, 'close'))) return;
    event.preventDefault();
    // Escape here closes the block alone: it must not stop the turn too.
    event.stopImmediatePropagation();
    if (!event.repeat) showSessions(toggles && !wide.open, redraw);
  }, true);
  document.addEventListener('pointerdown', event => wide.open && !event.target.closest?.('#session') && showSessions(false, redraw), true);
  addEventListener('resize', () => {
    if (!wide.open) return;
    shown.tasks = shown.taskPlaces = '';
    redraw();
  });
}

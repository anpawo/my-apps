// ⌘⌥L: the Sessions block grows sideways over the window. The rows in sight stay in the first column, every other session, of any desktop, appears
// in as few new columns as hold them; a card brings its window up. It leaves its place in the left column while it is wide, so nothing else moves.

import { $, make } from '../dom.js';
import { fadeRows, readRows, seenShare } from './column-flow.js';
import { groupNode } from './session-group.js';
import { REDUCED_MOTION_MS, shown } from './state.js';

const GROW_MS = 280;
// Closing, it lets the columns' rows fade before it shuts over them.
const CLOSE_AFTER_MS = 80;
const EASING = 'cubic-bezier(.16, 1, .3, 1)';
const COLUMN_PX = 220;
const COLUMN_GAP_PX = 14;
// The panel's side padding and borders.
const FRAME_PX = 22;
// How much taller the columns get at each try when the window has no room for all of them side by side.
const TALLER_BY_PX = 40;
// `kept`: the cards in sight when it opened, top to bottom, and how much of each was.
const wide = { open: false, scroll: 0, motion: null, kept: [] };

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

// A project taller than a column goes on in the next one, under its name again.
function cut({ name, cards }, room, tallOf) {
  const pieces = [];
  for (const card of cards) {
    const longer = { name, cards: [...(pieces.at(-1)?.cards ?? []), card] };
    if (pieces.length && tallOf(longer) <= room) pieces[pieces.length - 1] = longer;
    else pieces.push({ name, cards: [card] });
  }
  return pieces;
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

// Each column filled to its end, a project cut wherever that falls: more fits than with whole projects.
function poured(projects, room, gap, tallOf) {
  const columns = [];
  let tall = 0;
  for (const { name, cards } of projects) {
    let piece = null;
    for (const card of cards) {
      const longer = piece && { name, cards: [...piece.cards, card] }, alone = { name, cards: [card] };
      if (piece && tall - tallOf(piece) + tallOf(longer) <= room) {
        tall += tallOf(longer) - tallOf(piece);
        columns.at(-1)[columns.at(-1).length - 1] = piece = longer;
        continue;
      }
      piece = alone;
      if (columns.length && tall + gap + tallOf(alone) <= room) columns.at(-1).push(alone), tall += gap + tallOf(alone);
      else columns.push([alone]), tall = tallOf(alone);
    }
  }
  return columns;
}

// What stays in the first column: the cards that were in sight, less the most hidden one at either end until they fit.
function keptPieces(projects, room, gap, tallOf) {
  const pieces = () => projects.map(({ name, cards }) => ({ name, cards: cards.filter(card => wide.kept.some(({ id }) => id === card.node.dataset.id)) }))
    .filter(piece => piece.cards.length);
  const tall = all => all.reduce((sum, piece) => sum + gap + tallOf(piece), -gap);
  let kept = pieces();
  while (wide.kept.length > 1 && tall(kept) > room) {
    if (wide.kept[0].seen < wide.kept.at(-1).seen) wide.kept.shift();
    else wide.kept.pop();
    kept = pieces();
  }
  return kept;
}

// The projects drawn in `bar`: the first column as it was in sight, the rest shared between as few columns as its
// place's height allows. When the window is too narrow for them, projects are cut to
// fill each column, then the columns get taller and the block scrolls.
export function drawColumns(bar, projects) {
  $('session').style.height = `${placeHeight()}px`;
  const measured = make('div', 'bar-column');
  bar.replaceChildren(measured);
  bar.style.width = `${COLUMN_PX}px`;
  const gap = parseFloat(getComputedStyle(measured).rowGap) || 0;
  const known = new Map();
  const tallOf = piece => {
    const key = JSON.stringify(piece.cards.map(card => card.node.dataset.id));
    if (!known.has(key)) {
      measured.replaceChildren(groupNode(piece));
      known.set(key, measured.offsetHeight);
    }
    return known.get(key);
  };
  const across = innerWidth - 2 * $('side-left').offsetLeft - FRAME_PX;
  const most = Math.max(1, Math.floor((across + COLUMN_GAP_PX) / (COLUMN_PX + COLUMN_GAP_PX)));
  let room = Math.max(TALLER_BY_PX, columnRoom(bar));
  const first = keptPieces(projects, room, gap, tallOf);
  const stays = new Set(first.flatMap(piece => piece.cards));
  const others = projects.map(({ name, cards }) => ({ name, cards: cards.filter(card => !stays.has(card)) })).filter(piece => piece.cards.length);
  const free = Math.max(1, most - (first.length ? 1 : 0));
  const pack = () => {
    const pieces = others.flatMap(project => cut(project, room, tallOf)).map((piece, at) => ({ ...piece, at, tall: tallOf(piece) }));
    const columns = evenly(pieces, room, gap);
    if (columns.length > free) return poured(others, room, gap, tallOf);
    for (const column of columns) column.sort((a, b) => a.at - b.at);
    return columns.sort((a, b) => a[0].at - b[0].at);
  };
  let columns = pack();
  while (columns.length > free) {
    room += TALLER_BY_PX;
    columns = pack();
  }
  // A window one column wide lists them under those in sight.
  const all = !first.length ? columns : most === 1 ? [[...first, ...columns.flat()]] : [first, ...columns];
  bar.replaceChildren(...all.map(pieces => {
    const column = make('div', 'bar-column');
    column.append(...pieces.map(groupNode));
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
  if (open) {
    wide.scroll = tasks.scrollTop;
    wide.kept = rows.filter(row => row.node.matches('.card')).map(({ node, box }) => ({ id: node.dataset.id, seen: seenShare(box) })).filter(({ seen }) => seen > 0);
  }
  wide.open = open;
  panel.toggleAttribute('data-wide', open);
  shown.tasks = shown.taskPlaces = '';
  if (open) {
    redraw();
    fitWide();
    tasks.scrollTop = 0;
    fadeRows(rows);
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
  fadeRows(rows);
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

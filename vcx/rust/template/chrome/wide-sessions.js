// ⌘⌥L: the Sessions block grows over the window, its projects in columns, with the sessions of every desktop; a card
// brings its window up. It leaves its place in the left column while it is wide, so nothing else moves.

import { $ } from '../dom.js';
import { REDUCED_MOTION_MS, shown } from './state.js';

const GROW_MS = 280;
const EASING = 'cubic-bezier(.16, 1, .3, 1)';
const COLUMN_PX = 220;
const COLUMN_GAP_PX = 14;
// The panel's side padding and borders.
const FRAME_PX = 22;
// Under this many rows a column looks empty: fewer columns are drawn, unless each is a project.
const ROWS_AT_LEAST = 10;
const wide = { open: false, scroll: 0, motion: null };

export const sessionsWide = () => wide.open;

// The groups' rows (names and cards) shared between as many columns as fit, each group whole in one column unless it
// is longer than a fair share, then continued under its name.
export function columnsOf(groups) {
  const total = groups.reduce((sum, group) => sum + group.rows.length + 1, 0);
  const room = innerWidth - 2 * $('side-left').offsetLeft - FRAME_PX;
  const fit = Math.max(1, Math.floor((room + COLUMN_GAP_PX) / (COLUMN_PX + COLUMN_GAP_PX)));
  const count = Math.max(1, Math.min(fit, Math.max(groups.length, Math.ceil(total / ROWS_AT_LEAST))));
  const share = Math.max(ROWS_AT_LEAST, Math.ceil(total / count));
  const columns = Array.from({ length: count }, () => ({ pieces: [], tall: 0 }));
  for (const { rows, ...group } of groups) {
    for (let from = 0; from < rows.length; from += share) {
      const piece = rows.slice(from, from + share);
      const column = columns.reduce((least, each) => each.tall < least.tall ? each : least);
      column.pieces.push({ ...group, rows: piece });
      column.tall += piece.length + 1;
    }
  }
  return columns.filter(column => column.pieces.length).map(column => column.pieces);
}

const sizeOf = node => ({ width: `${node.offsetWidth}px`, height: `${node.offsetHeight}px` });

// The size its columns need: never less than its place, never more than the window's height.
export function fitWide() {
  if (!wide.open) return;
  const panel = $('session'), tasks = $('tasks'), bar = tasks.querySelector('.bar');
  const count = Math.max(1, bar.children.length);
  const width = count * COLUMN_PX + (count - 1) * COLUMN_GAP_PX;
  bar.style.width = `${width}px`;
  const rest = tasks.querySelector('header').offsetHeight + bar.offsetHeight;
  const styles = getComputedStyle(tasks), frame = getComputedStyle(panel);
  const height = rest + ['rowGap', 'paddingBottom'].reduce((sum, key) => sum + (parseFloat(styles[key]) || 0), 0)
    + ['paddingBottom', 'borderTopWidth', 'borderBottomWidth'].reduce((sum, key) => sum + (parseFloat(frame[key]) || 0), 0);
  panel.style.width = `${width + FRAME_PX}px`;
  panel.style.height = `${Math.min($('side-left').clientHeight, Math.max(wide.place, Math.ceil(height)))}px`;
}

function play(from, to, done) {
  wide.motion?.cancel();
  if (document.hidden) return done?.();
  const calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  const steps = calm ? [{ opacity: .4 }, { opacity: 1 }] : [from, to];
  const motion = $('session').animate(steps, { duration: calm ? REDUCED_MOTION_MS : GROW_MS, easing: EASING });
  wide.motion = motion;
  motion.finished.then(() => done?.(), () => {});
}

export function showSessions(open, redraw) {
  if (open === wide.open) return;
  const panel = $('session'), tasks = $('tasks'), from = sizeOf(panel);
  wide.motion?.cancel();
  delete panel.dataset.closing;
  if (open) {
    wide.place = panel.offsetHeight;
    wide.scroll = tasks.scrollTop;
  }
  wide.open = open;
  panel.toggleAttribute('data-wide', open);
  shown.tasks = shown.taskPlaces = '';
  if (open) {
    redraw();
    fitWide();
    play(from, sizeOf(panel));
    return;
  }
  for (const node of [panel, tasks.querySelector('.bar')]) node.style.removeProperty('width');
  panel.style.removeProperty('height');
  redraw();
  tasks.scrollTop = wide.scroll;
  const to = sizeOf(panel);
  // Over the window until it is back at its place's size.
  panel.dataset.closing = '';
  Object.assign(panel.style, to);
  play(from, to, () => {
    delete panel.dataset.closing;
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

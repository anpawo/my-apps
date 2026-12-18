// A turn's thoughts, actions and hooks in one popup (17/12: "open in a popup instead when clicked, easily groupable by
// blocks and escape closes the popup"): the bar dialog (template 33), one block per kind (WT-080) whose band folds it,
// zooming in over a veil as a picture's preview does (template 22). Escape, the cross or the veil closes it.
// It holds the transcript's own nodes while open, so an action folds and opens there as in the chat; closing hands
// them back through the `restore` its section last gave.

import { make } from '../dom.js';
import { icon, oneLine } from '../chrome/parts.js';
import { openBody } from './actions.js';
import { reducedMotion } from './page.js';
import { zoomPop } from './pictures.js';
import { place } from './sections.js';
import { GLIDE_EASING, WORK_GLIDE_MS } from './state.js';

const QUICK_MOTION = { dur: 100, out: 100, from: 100, blur: 0 };
const SMALLEST_TITLE_PX = 15;

const overlay = make('div');
overlay.id = 'turn-details';
overlay.hidden = true;
const veil = make('div', 'veil');
const card = make('section', 'dialog light');
card.role = 'dialog';
card.ariaLabel = 'Thoughts, actions and hooks';
card.tabIndex = -1;
const bar = make('header', 'bar');
const named = make('div');
const heading = make('p');
named.append(heading);
const cross = make('button', 'round react x');
cross.type = 'button';
cross.ariaLabel = 'Close';
cross.innerHTML = icon('close');
bar.append(named);
const body = make('div', 'body');
card.append(bar, body, cross);
overlay.append(veil, card);
document.body.append(overlay);
const fitTitle = oneLine(heading, { min: SMALLEST_TITLE_PX });

// One block per kind, made once: `{ part, words, inside }`.
const blocks = new Map();
// The section shown, `{ id, restore }`, and what had the focus before it opened.
let shown = null;
let returnTo = null;

function block(kind) {
  if (!blocks.has(kind)) {
    const part = make('div', 'part');
    part.dataset.kind = kind;
    const band = make('button', 'band');
    band.type = 'button';
    const words = make('span', 'words');
    band.append(words, make('span', 'mark'));
    const inside = make('div', 'part-body');
    band.addEventListener('click', () => fold(part, inside, !part.classList.contains('folded')));
    part.append(band, inside);
    blocks.set(kind, { part, words, inside });
  }
  return blocks.get(kind);
}

function fold(part, inside, folded) {
  // Held where it stands, so the band just clicked stays under the pointer as the card grows or shrinks.
  card.style.top = `${card.getBoundingClientRect().top}px`;
  card.style.translate = '-50% 0';
  inside.getAnimations().forEach(motion => motion.cancel());
  const from = inside.hidden ? 0 : inside.getBoundingClientRect().height;
  inside.hidden = false;
  const to = folded ? 0 : inside.getBoundingClientRect().height;
  part.classList.toggle('folded', folded);
  const done = () => { inside.hidden = folded; };
  if (reducedMotion.matches || document.hidden) return done();
  inside.animate({ height: [`${from}px`, `${to}px`], opacity: folded ? [1, 0] : [0, 1], overflow: ['hidden', 'hidden'] },
    { duration: WORK_GLIDE_MS, easing: GLIDE_EASING }).onfinish = done;
}

// `groups`: `{ kind, words, nodes }` in the order they show; a folded action block is opened to show its rows.
function fill(groups) {
  place(body, groups.map(({ kind, words, nodes }) => {
    const { part, words: side, inside } = block(kind);
    if (side.textContent !== words) side.textContent = words;
    for (const node of nodes) if (node.tagName === 'DETAILS' && !node.open) {
      openBody(node);
      node.open = true;
    }
    place(inside, nodes);
    return part;
  }));
}

export const detailsOpen = () => !overlay.hidden && !overlay.closing;

// The section and block the popup shows, for a live update to open it again in the new build.
export const detailsShown = () => (shown && detailsOpen() ? { id: shown.id, kind: shown.kind } : null);

// Opens the popup on a section, its `kind` block unfolded and scrolled to.
export function openDetails(id, title, groups, kind, restore) {
  if (shown && shown.id !== id) shown.restore();
  shown = { id, restore, kind };
  if (heading.textContent !== title) heading.textContent = title;
  fill(groups);
  const opening = !detailsOpen();
  if (opening) {
    // A close still running is dropped, or its end would hide the popup just opened.
    if (overlay.closing) overlay.getAnimations({ subtree: true }).forEach(motion => motion.cancel());
    overlay.closing = null;
    overlay.classList.remove('closing');
    returnTo = document.activeElement;
    card.style.top = card.style.translate = '';
    overlay.hidden = false;
    fitTitle();
  }
  const asked = blocks.get(kind);
  if (asked?.part.classList.contains('folded')) {
    asked.part.classList.remove('folded');
    asked.inside.hidden = false;
  }
  // Measured before the zoom scales the card.
  if (asked) body.scrollTop += asked.part.getBoundingClientRect().top - body.getBoundingClientRect().top;
  if (!opening) return;
  zoomPop(card, veil, true, reducedMotion.matches ? QUICK_MOTION : {});
  card.focus({ preventScroll: true });
}

// A section drawn again while the popup shows it keeps its nodes there; false when the popup shows another.
export function refreshDetails(id, groups, restore) {
  if (shown?.id !== id) return false;
  shown.restore = restore;
  fill(groups);
  return true;
}

export function closeDetails() {
  if (!detailsOpen()) return;
  overlay.classList.add('closing');
  const closing = zoomPop(card, veil, false, reducedMotion.matches ? QUICK_MOTION : {}).then(() => {
    if (overlay.closing !== closing) return;
    overlay.hidden = true;
    overlay.classList.remove('closing');
    overlay.closing = null;
    const was = shown;
    shown = null;
    was?.restore();
  }, () => {});
  overlay.closing = closing;
  if (card.contains(document.activeElement)) document.activeElement.blur();
  if (returnTo?.isConnected) returnTo.focus({ preventScroll: true });
  returnTo = null;
}

cross.addEventListener('click', closeDetails);
veil.addEventListener('click', closeDetails);
document.addEventListener('keydown', event => {
  if (!detailsOpen() || event.defaultPrevented || !window.vcxKeys.is(event, 'close')) return;
  // Its own Escape: the turn goes on.
  event.preventDefault();
  event.stopPropagation();
  closeDetails();
}, true);

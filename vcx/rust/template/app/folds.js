// Blocks he folds and unfolds, and how they glide.

import { make } from '../dom.js';
import { reducedMotion } from './page.js';
import { openBody } from './actions.js';
import { GLIDE_EASING, shared, unfolded, WORK_GLIDE_MS } from './state.js';

const ACTION_GLIDE_MS = 250;
// A work block the reader opens keeps its place and grows down: the end is not followed until its glide is over.
const GROW_DOWN_MS = WORK_GLIDE_MS + 100;
export let unpinnedUntil = 0;
const DETAILED = /^(work|action)\b/;

// A fold remembers that the reader opened it, so a redraw of its row does not close it. `opened` is where it is
// going: a fold shutting stays open until its glide ends. One shared listener per event, its key read from here.
const foldKeys = new WeakMap();

function rememberFold(event) {
  const details = event.currentTarget;
  const key = foldKeys.get(details);
  if (details.open) openBody(details);
  if (!details.classList.contains('gliding')) details.classList.toggle('opened', details.open);
  if (details.classList.contains('opened')) unfolded.add(key);
  else unfolded.delete(key);
}

function clickFold(event) {
  const details = event.currentTarget.parentElement;
  event.preventDefault();
  // Opened by the hover, a click keeps the work block open instead of shutting it.
  if (details.dataset.hovered === 'true') return void delete details.dataset.hovered;
  const opening = !details.classList.contains('opened');
  if (opening) growDown();
  glide(details, opening);
}

export function bindFold(details, key, className) {
  details.open = unfolded.has(key) || (shared.detailsOn && DETAILED.test(className));
  if (details.open) details.classList.add('opened');
  foldKeys.set(details, key);
  details.addEventListener('toggle', rememberFold);
  details.firstElementChild.addEventListener('click', clickFold);
  return details;
}

export function fold(key, className, ...title) {
  const details = make('details', className);
  const summary = make('summary');
  summary.append(...title);
  details.append(summary);
  return bindFold(details, key, className);
}

// Followed at its end, the transcript would keep the end in place and push an opening fold's first steps up out of view.
export function growDown() {
  shared.atEnd = false;
  unpinnedUntil = performance.now() + GROW_DOWN_MS;
}

// Opens or shuts a fold smoothly, its height and its content's opacity on one clock.
export function glide(details, open, done) {
  const ms = details.classList.contains('work') ? WORK_GLIDE_MS : ACTION_GLIDE_MS;
  if (open) openBody(details);
  details.classList.toggle('opened', open);
  if (reducedMotion.matches || !details.isConnected) {
    details.open = open;
    if (done) done();
    return;
  }
  const from = details.getBoundingClientRect().height;
  details.getAnimations().forEach(motion => motion.cancel());
  details.classList.add('gliding');
  details.open = open;
  const to = details.getBoundingClientRect().height;
  details.open = true;
  const timing = { duration: ms, easing: GLIDE_EASING };
  for (const child of [...details.children].slice(1)) child.animate({ opacity: open ? [0, 1] : [1, 0] }, timing);
  details.animate({ height: [`${from}px`, `${to}px`] }, timing).onfinish = () => {
    details.classList.remove('gliding');
    details.open = open;
    if (done) done();
  };
}

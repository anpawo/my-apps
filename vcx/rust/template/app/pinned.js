// The question pinned over its answer, and the long ones folded.

import { list, reducedMotion, transcript } from './page.js';
import { growDown } from './folds.js';
import { data, FOLDED_QUESTION_LINES, FRESH_QUESTION_LINES, GLIDE_EASING, rows, shared } from './state.js';

const QUESTION_GLIDE_MS = 300;
// Pinned over its exchange, an open question taller than this share of the transcript scrolls inside its bubble; in
// its place it opens whole and the transcript scrolls.
const QUESTION_CAP = 0.6;
// A pinned question slides off the top, or back on, in 0.2 s as the next question comes into view or leaves it.
const PIN_SLIDE_MS = 200;

let freshNode = null;

function latestQuestionNode() {
  for (let at = shared.ids.length - 1; at >= 0; at--) {
    const row = data.get(shared.ids[at]);
    if (row?.kind === 'user' && !row.items[0]?.from) return rows.get(row.id) ?? null;
  }
  return null;
}

// A question that stops being the last one he sent is measured again against the lower limit, and the new last one
// against the higher.
function followFreshQuestion() {
  const fresh = latestQuestionNode();
  if (fresh === freshNode) return;
  for (const node of [freshNode, fresh]) {
    const bubble = node?.querySelector('.question > .bubble');
    if (bubble) bubble.dataset.measure = 'true';
  }
  freshNode = fresh;
}

// Read every height first, then fold: one layout for a whole thread, none when no question waits.
export function measureQuestions() {
  followFreshQuestion();
  const waiting = list.querySelectorAll('.bubble[data-measure]');
  if (!waiting.length) return;

  // Clear bookkeeping attributes before the first layout read.
  for (const bubble of waiting) delete bubble.dataset.measure;

  const line = parseFloat(getComputedStyle(transcript).lineHeight);
  const tall = Array.from(waiting, bubble => {
    const lines = freshNode?.contains(bubble) ? FRESH_QUESTION_LINES : FOLDED_QUESTION_LINES;
    return bubble.querySelector('.message').scrollHeight > lines * line;
  });
  waiting.forEach((bubble, index) => {
    if (bubble.classList.contains('long') !== tall[index]) {
      bubble.classList.toggle('long', tall[index]);
    }
  });
}

// Changes the question's height on one clock with its text.
function openQuestion(bubble, open) {
  if (bubble.classList.contains('open') === open) return;
  const message = bubble.querySelector('.message');
  const from = message.getBoundingClientRect().height;
  const row = bubble.closest('.row.heading.stuck');
  capQuestion(message, open && Boolean(row));
  if (open && !row) growDown();
  bubble.classList.toggle('open', open);
  if (!open && row && bubble.classList.contains('long')) shrinkPinnedRow(row);
  if (reducedMotion.matches) return;
  const to = message.getBoundingClientRect().height;
  message.animate({ height: [`${from}px`, `${to}px`] }, { duration: QUESTION_GLIDE_MS, easing: GLIDE_EASING });
}

function capQuestion(message, pinned) {
  message.style.maxHeight = pinned ? `${transcript.clientHeight * QUESTION_CAP}px` : '';
}

// A long question opened in its place, then pinned, still holds its open height: shut, it would leave a hole that
// tall under its first line. Its row shrinks with it, and what follows comes up to it without sliding beneath it.
function shrinkPinnedRow(row) {
  const section = row.parentElement;
  const from = row.offsetHeight;
  row.style.removeProperty('height');
  const to = row.offsetHeight;
  row.style.height = `${Math.min(from, to)}px`;
  if (to >= from) return;

  const above = () => transcript.getBoundingClientRect().top - section.getBoundingClientRect().top;
  const start = above();
  const end = Math.max(0, start - (from - to));
  const clicked = shared.readerAt;
  const follow = () => {
    if (!row.isConnected || shared.readerAt !== clicked) return;
    const share = (from - row.getBoundingClientRect().height) / (from - to);
    transcript.scrollTop += start + (end - start) * share - above();
  };
  if (reducedMotion.matches) return follow();
  const motion = row.animate({ height: [`${from}px`, `${to}px`] }, { duration: QUESTION_GLIDE_MS, easing: GLIDE_EASING });
  const frame = () => {
    if (motion.playState !== 'running') return;
    follow();
    requestAnimationFrame(frame);
  };
  frame();
  motion.finished.then(follow, () => {});
}

// A question whose first line holds all of it has nothing to open.
export function toggleQuestion(bubble) {
  const open = bubble.classList.contains('open');
  const message = bubble.querySelector('.message');
  if (!open && message.scrollHeight <= message.clientHeight + 1) return;
  openQuestion(bubble, !open);
}

// The stuck question (its section scrolled under it) casts a shadow that sets it above the transcript. It pins only
// while none of his other questions is in view: once the next one shows, it slides off and stays in its place.
let lifted = null;
let unpinning = null;

export function liftPinned() {
  const view = transcript.getBoundingClientRect();
  const hit = document.elementFromPoint(list.getBoundingClientRect().left + 1, view.top + 1);
  const section = hit && hit.closest('.turn');
  const heading = section && section.querySelector(':scope > .row.heading');
  const passed = Boolean(heading) && section.getBoundingClientRect().top < view.top - 1;
  const next = passed ? nextQuestion(section) : null;
  const crowded = Boolean(next) && next.getBoundingClientRect().top < view.bottom;
  // Set only on a change: DOMTokenList writes the attribute even when it holds the class already.
  if (heading && !passed && heading.classList.contains('unpinned')) heading.classList.remove('unpinned');
  if (crowded && heading === lifted) return slideOff(heading);
  if (unpinning) unpinning.cancel();
  unpinning = null;
  if (crowded && !heading.classList.contains('unpinned')) heading.classList.add('unpinned');
  const stuck = passed && !crowded ? heading : null;
  if (stuck === lifted) return;
  if (lifted) unlift(lifted);
  if (stuck) {
    const back = stuck.classList.contains('unpinned');
    stuck.classList.remove('unpinned');
    // The row keeps its height while its bubble shrinks or opens: changing it would move the exchange under the
    // reader, so the opened bubble lies over it instead.
    stuck.style.height = `${stuck.offsetHeight}px`;
    stuck.classList.add('stuck');
    const open = stuck.querySelector('.bubble.open .message');
    if (open) capQuestion(open, true);
    if (back) stuck.animate(pinSlide(), { duration: PIN_SLIDE_MS, easing: GLIDE_EASING });
  }
  lifted = stuck;
}

function nextQuestion(section) {
  for (let next = section.nextElementSibling; next; next = next.nextElementSibling) {
    if (next.matches('.turn')) return next.querySelector(':scope > .row.heading');
  }
  return null;
}

const pinSlide = () => reducedMotion.matches
  ? { opacity: [0, 1] }
  : { opacity: [0, 1], transform: ['translateY(-100%)', 'none'] };

function slideOff(row) {
  if (unpinning) return;
  unpinning = row.animate(pinSlide(), { duration: PIN_SLIDE_MS, easing: GLIDE_EASING, direction: 'reverse', fill: 'forwards' });
  const animation = unpinning;
  animation.finished.then(() => {
    animation.cancel();
    unpinning = null;
    row.classList.add('unpinned');
    unlift(row);
    if (lifted === row) lifted = null;
  }, () => {});
}

function unlift(row) {
  row.classList.remove('stuck');
  row.style.removeProperty('height');
  const bubble = row.querySelector('.bubble.open');
  if (bubble) openQuestion(bubble, false);
}

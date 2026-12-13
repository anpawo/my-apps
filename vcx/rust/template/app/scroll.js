// Where the transcript is scrolled: kept at its end until he reads further up.

import { $ } from '../dom.js';
import { list, reducedMotion, transcript } from './page.js';
import { unpinnedUntil } from './folds.js';
import { slideNow } from './window.js';
import { liftPinned } from './pinned.js';
import { shared } from './state.js';

// New content keeps the view pinned to the end only when the reader was already this close to it.
const PINNED_DISTANCE_PX = 48;
// A scroll this soon after the reader's wheel, scroll key or the page moving the view for him is his: only such a
// scroll away from the end stops the following; one the page makes (a fold, a picture loading) never does.
const READER_SCROLL_MS = 600;
const SCROLL_KEYS = new Set(['PageUp', 'PageDown', 'ArrowUp', 'ArrowDown', 'Home', 'End', ' ']);
// Where the transcript ends, from the rows' own box: its scrollHeight also counts a bubble still gliding in from the
// composer (composer.js), whose transform reaches below the rows, and scrolling there flung the bubble off the top.
const endTop = () => {
  const box = list.getBoundingClientRect(), view = transcript.getBoundingClientRect();
  return Math.max(0, box.bottom - view.top + transcript.scrollTop + parseFloat(getComputedStyle(transcript).paddingBottom) - transcript.clientHeight);
};
// A sent message's way to the new end: where the view stands meanwhile, on the clock of the message's flight.
export let drift = null;
let held = false;
const reader = () => held || performance.now() - shared.readerAt < READER_SCROLL_MS;
// A transcript that shrank under the reader (a fold closed, a thread redrawn shorter) clamps its scroll without
// always firing `scroll`: the end is checked again there too, or Back to latest stays up with nothing below.
export const reachedEnd = () => {
  const near = endTop() - transcript.scrollTop < PINNED_DISTANCE_PX;
  if (near && performance.now() >= unpinnedUntil) shared.atEnd = true;
  return near;
};
// Back to latest shows once the reader has scrolled away from the end.
transcript.addEventListener('scroll', () => {
  if (!reachedEnd() && reader()) shared.atEnd = false;
  slideNow();
  $('latest').hidden = shared.atEnd;
  liftPinned();
}, { passive: true });
transcript.addEventListener('wheel', () => {
  shared.readerAt = performance.now();
  endDrift();
}, { passive: true });
transcript.addEventListener('pointerdown', () => {
  held = true;
  endDrift();
});
document.addEventListener('pointerup', () => {
  if (held) shared.readerAt = performance.now();
  held = false;
}, true);
document.addEventListener('keydown', event => {
  if (SCROLL_KEYS.has(event.key) && !event.target.closest?.('input, textarea, [contenteditable]')) shared.readerAt = performance.now();
}, true);
// Find landing on a match, or a live update putting back where he had scrolled.
document.addEventListener('vcx:reading', () => {
  shared.atEnd = false;
  shared.readerAt = performance.now();
});
// A sent message brings the transcript to its end and keeps it there until the message's row
// is drawn, and while the reader is at the end it stays there as the transcript shrinks (the composer growing as he
// types) or its rows grow after they are drawn (streamed text, pictures): no Back to latest for either.
// The chat holds still from Return until the row is drawn, then glides up to the new end as the message flies.
document.addEventListener('vcx:sending', () => {
  endDrift();
  if (shared.atEnd && !reducedMotion.matches) drift = { top: transcript.scrollTop, stop: null, timer: 0 };
});
document.addEventListener('vcx:sent', () => {
  shared.sent = true;
  shared.atEnd = true;
  toEnd();
  if (drift) drift.timer = setTimeout(glideToEnd, composer.FLIGHT_HOLD_MS);
});

// The end, or the drift's place on the way to it: past the end (the composer just shrank) the rows get room below.
export function toEnd() {
  if (!drift) return void (transcript.scrollTop = endTop());
  const past = Math.max(0, Math.ceil(drift.top - endTop()));
  list.style.marginBottom = past ? `${past}px` : '';
  transcript.scrollTop = drift.top;
}

export function glideToEnd() {
  if (!drift || drift.stop) return;
  clearTimeout(drift.timer);
  drift.stop = composer.ride(share => {
    drift.top += (endTop() - drift.top) * share;
    toEnd();
  }, endDrift);
}

function endDrift() {
  if (!drift) return;
  clearTimeout(drift.timer);
  drift.stop?.();
  drift = null;
  list.style.marginBottom = '';
  if (shared.atEnd) toEnd();
}

const follow = new ResizeObserver(() => {
  slideNow();
  if (shared.atEnd) toEnd();
  else if (reachedEnd()) $('latest').hidden = true;
});
follow.observe(transcript);
follow.observe($('rows'));

// How far the rows still have to rise: a sent message flies to where its bubble will stand, not to where it is.
// In whole pixels, as the transcript scrolls: a fraction landed it a pixel above its bubble.
export const toRise = () => drift ? Math.floor(endTop()) - transcript.scrollTop : 0;

// A sent message's flight from the composer to its place in the transcript.

import { $, make } from '../dom.js';
import { form, input } from './layout.js';
import { FLIGHT_HOLD_MS, prompts } from './state.js';

// The send flight, as One Text's `fly`: 380 ms on an ease-out of the fourth power; a send waits 5 s for its row.
const FLIGHT_MS = 380;
const FLIGHT_EASE_POWER = 4;
const FLIGHT_WAIT_MS = 5000;
const FLIGHT_FRAME_GRACE_MS = 100;
const FLIGHT_HOLD_FADE_MS = 120;
export let flight = null;

function endFlight() {
  clearTimeout(flight?.timer);
  clearTimeout(flight?.holding);
  flight?.held?.remove();
  flight = null;
  form.classList.remove('flying');
}

// The sent message leaves the composer as its bubble (One Text's `fly`): at Return a copy
// takes the composer's place, its frame exactly the composer's and its lines exactly where they were typed, so the
// composer never shows empty while the worker answers. Once the row is drawn the copy shrinks from that frame to the
// bubble's, which it tracks every frame while the transcript scrolls and the composer shrinks, its text sliding to
// the bubble's padding.
// The bubble stays hidden until the copy lands on it. A message taller than the transcript lands on its last lines.
// One already shown before the send never flies.
export function prepareFlight(text, images) {
  endFlight();
  if (window.matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  const box = input.getBoundingClientRect(), style = getComputedStyle(input);
  const [top, right, bottom, left] = ['Top', 'Right', 'Bottom', 'Left'].map(side => parseFloat(style[`padding${side}`]));
  const lines = { left: box.left + left, top: box.top + top, width: input.clientWidth - left - right, height: box.height - top - bottom };
  const frame = form.getBoundingClientRect();
  flight = { text, images, previous: new Set(prompts.keys()), frame, lines, scrolled: input.scrollTop, sent: performance.now(), timer: setTimeout(endFlight, FLIGHT_WAIT_MS) };
  flight.held = heldCopy(frame, lines, style);
  flight.holding = setTimeout(releaseHeld, FLIGHT_HOLD_MS);
  form.classList.add('flying');
}

// A row that is slow to come leaves the composer to him: the held copy fades, and the flight starts from the
// composer's old frame once the row is drawn.
function releaseHeld() {
  const held = flight?.held;
  if (!held) return;
  flight.held = null;
  held.animate([{ opacity: 1 }, { opacity: 0 }], { duration: FLIGHT_HOLD_FADE_MS, easing: 'ease-out' }).finished.then(() => held.remove(), () => held.remove());
}

// The flying box, the bubble's own look (its corner and its fill are the composer's too), standing on `frame`, the composer's box.
function flightBox(className, frame) {
  const ghost = make('div', `${className} flight-box`);
  ghost.setAttribute('aria-hidden', 'true');
  document.body.append(ghost);
  // Read before the box's own padding is zeroed below.
  ghost.inset = bubbleInset(ghost);
  Object.assign(ghost.style, { position: 'fixed', margin: '0', padding: '0', boxSizing: 'border-box', overflow: 'hidden', zIndex: '40', pointerEvents: 'none', transform: 'none',
    left: `${frame.left}px`, top: `${frame.top}px`, width: `${frame.width}px`, height: `${frame.height}px` });
  return ghost;
}

// The copy shown at Return: the composer's own lines in its own type, scrolled as the composer was.
function heldCopy(frame, lines, style) {
  const ghost = flightBox('bubble', frame);
  const from = typedAt(frame, lines, ghost.inset);
  const typed = make('div', 'flight-typed');
  typed.textContent = input.value;
  Object.assign(typed.style, { position: 'absolute', left: `${from.left}px`, top: `${from.top - input.scrollTop}px`, width: `${lines.width}px`, margin: '0', padding: '0',
    font: style.font, letterSpacing: style.letterSpacing, whiteSpace: style.whiteSpace, overflowWrap: style.overflowWrap, tabSize: style.tabSize, color: style.color });
  ghost.append(typed);
  return ghost;
}

// Where the bubble shows in the transcript now, and whether only its last lines fit. Exactly where it stands: lifted
// for a scroll still to come, the copy landed above the bubble and then dropped onto it.
function landing(bubble) {
  const drawn = bubble.getBoundingClientRect();
  const measured = new DOMRect(drawn.x, drawn.y - (window.vcx?.toRise() ?? 0), drawn.width, drawn.height);
  const view = ($('transcript') || document.body).getBoundingClientRect();
  const top = Math.max(measured.top, view.top);
  const bottom = Math.max(top, Math.min(measured.bottom, view.bottom));
  return { left: measured.left, top, width: measured.width, height: bottom - top, tall: bottom - top < measured.height };
}

export function land() {
  if (!flight) return;
  if (performance.now() - flight.sent > FLIGHT_WAIT_MS) return endFlight();
  const same = prompt => prompt.text === flight.text && prompt.images.join('\n') === flight.images.join('\n');
  const id = [...prompts.keys()].find(key => !flight.previous.has(key) && same(prompts.get(key)));
  const bubble = id && document.querySelector(`[data-row="${CSS.escape(id)}"] .bubble`);
  if (!bubble) return;
  const inset = bubbleInset(bubble);
  const origin = flight.frame;
  const from = typedAt(origin, flight.lines, inset);
  const flown = flight;
  const held = flight.held;
  flight.held = null;
  endFlight();
  const first = landing(bubble);
  if (first.width === 0 || first.height === 0) return void held?.remove();
  const ghost = held || flightBox(bubble.className, origin);
  // A long question folds to its first line only once landed: its box closes over the whole text on the way.
  ghost.className = `${bubble.className} flight-box`;
  ghost.classList.remove('long');
  ghost.dataset.flight = id;
  // The composer's lines give way to the bubble's in one frame, at the same place: faded across each other, the two
  // wrapped and spaced differently showed as a second text under the first.
  ghost.querySelector('.flight-typed')?.remove();
  ghost.append(flightContent(bubble, first, inset));
  const content = ghost.lastElementChild;
  const edge = first.tall ? 'bottom' : 'top';
  const place = { left: origin.left, top: origin.top, width: origin.width, height: origin.height };
  const text = { x: from.left, y: first.tall ? from.bottom : from.top - flown.scrolled };
  let opacity = 1;
  const draw = () => {
    for (const side of ['left', 'top', 'width', 'height']) ghost.style[side] = `${place[side]}px`;
    ghost.style.opacity = String(opacity);
    content.style.left = `${text.x}px`;
    content.style[edge] = `${text.y}px`;
  };
  // The row can be drawn again mid-flight (the provider's echo): its bubble is looked up on every frame.
  const selector = `[data-row="${CSS.escape(id)}"] .bubble`;
  let target = bubble;
  target.style.visibility = 'hidden';
  draw();
  ride(share => {
    const current = document.querySelector(selector);
    if (current && current !== target) {
      target.style.visibility = '';
      target = current;
      target.style.visibility = 'hidden';
    }
    const to = target.isConnected ? landing(target) : first;
    const near = (value, goal) => value + (goal - value) * share;
    for (const side of ['left', 'top', 'width', 'height']) place[side] = near(place[side], to[side]);
    text.x = near(text.x, inset.x);
    text.y = near(text.y, inset.y);
    // A message the agent has not read yet is dimmed in the chat.
    if (target.isConnected) opacity = near(opacity, parseFloat(getComputedStyle(target).opacity));
    draw();
  }, () => {
    target.style.visibility = '';
    ghost.remove();
  });
}

// The flight's clock, shared by the message and the transcript that makes room for it (app.js). Each frame covers a
// `share` of the way left, so a goal that moves on the way is reached without a jump. It starts on the first frame
// after the row is drawn, or the time that drawing took would be skipped. A hidden or covered window gets no frames:
// the ride is over once its time is up, whatever was drawn.
export function ride(move, done) {
  let started = null, left = 1, over = false;
  const finish = () => {
    if (over) return;
    over = true;
    clearTimeout(timer);
    done();
  };
  const limit = () => setTimeout(finish, FLIGHT_MS + FLIGHT_FRAME_GRACE_MS);
  let timer = limit();
  const frame = now => {
    if (over) return;
    if (started === null) {
      started = now;
      clearTimeout(timer);
      timer = limit();
    }
    const rest = Math.max(0, 1 - (now - started) / FLIGHT_MS) ** FLIGHT_EASE_POWER;
    move(1 - rest / left);
    left = rest;
    if (rest === 0) return finish();
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  return () => {
    over = true;
    clearTimeout(timer);
  };
}

// The flying box stands as far around the text as the bubble's padding and border, read from the page so the two
// never part; its content is placed inside the border, by the padding alone.
function bubbleInset(bubble) {
  const style = getComputedStyle(bubble);
  const [x, right, edgeX, edgeRight] = [style.paddingLeft, style.paddingRight, style.borderLeftWidth, style.borderRightWidth].map(parseFloat);
  // Not `clientWidth`: rounded down to a whole pixel, it wrapped a short message onto a second line as it flew.
  return { x, y: parseFloat(style.paddingTop), edgeX, edgeY: parseFloat(style.borderTopWidth),
    text: bubble.getBoundingClientRect().width - x - right - edgeX - edgeRight };
}

// Where the typed lines stand inside the composer's frame, from the box's inner edge as the bubble's padding is.
function typedAt(frame, lines, inset) {
  return { left: lines.left - frame.left - inset.edgeX, top: lines.top - frame.top - inset.edgeY,
    bottom: frame.top + frame.height - lines.top - lines.height - inset.edgeY };
}

// A copy of the bubble's content at its own width, so it never rewraps on the way.
function flightContent(bubble, first, inset) {
  const content = make('div');
  Object.assign(content.style, { position: 'absolute', left: `${inset.x}px`, width: `${inset.text}px`, [first.tall ? 'bottom' : 'top']: `${inset.y}px` });
  for (const child of bubble.children) content.append(child.cloneNode(true));
  return content;
}

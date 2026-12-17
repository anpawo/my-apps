// A picture shown beside the pointer, or opened whole.

import { $, make } from '../dom.js';
import { data, shared } from './state.js';

const HOVER_PREVIEW_GAP_PX = 8;

// ---- Effect: zoom and blur popup. Copy from here ----
// Opens or closes the popup and its veil on one clock and one curve. Opening, the popup settles from `from` % of its
// size to 100 %, unblurring `blur` px and fading in from 0, in `dur` ms on a slow-start curve (an ease-out jumped to
// 20-45 % opacity in two frames). Closing, it grows back, blurs and fades in `out` ms, speeding up as it goes.
export async function zoomPop(pop, veil, open, { dur = 400, out = 250, from = 108, blur = 8 } = {}) {
  const shut = { opacity: 0, scale: from / 100, filter: `blur(${blur}px)` }, shown = { opacity: 1, scale: 1, filter: 'blur(0)' };
  const way = { duration: open ? dur : out, easing: open ? 'cubic-bezier(.4,0,.2,1)' : 'cubic-bezier(.4,0,1,1)', fill: 'both' };
  pop.classList.add('open');
  veil.classList.add('open');
  const moves = [veil.animate({ opacity: open ? [0, 1] : [1, 0] }, way), pop.animate(open ? [shut, shown] : [shown, shut], way)];
  // Held for the popup's first paint (its backdrop blur and content), else that paint eats the start of the zoom.
  if (open) { moves.forEach(m => m.pause()); await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); moves.forEach(m => m.play()); }
  await Promise.all(moves.map(m => m.finished));
  if (!open) { pop.classList.remove('open'); veil.classList.remove('open'); }
  moves.forEach(m => m.cancel());
}
// ---- End of effect ----

const imageHover = make('img', 'image-hover');
imageHover.alt = '';
imageHover.hidden = true;
document.body.append(imageHover);
export let hoveredImage = null;

export function hideImageHover() {
  hoveredImage = null;
  imageHover.hidden = true;
}

function placeImageHover() {
  if (!hoveredImage?.isConnected || !imageHover.naturalWidth) return;
  const pill = hoveredImage.getBoundingClientRect();
  const gap = HOVER_PREVIEW_GAP_PX;
  imageHover.hidden = false;
  const { offsetWidth: width, offsetHeight: height } = imageHover;
  const above = pill.top - height - gap;
  const top = above >= gap ? above : pill.bottom + gap;
  const left = (pill.left + pill.right - width) / 2;
  imageHover.style.top = Math.max(gap, Math.min(top, innerHeight - height - gap)) + 'px';
  imageHover.style.left = Math.max(gap, Math.min(left, innerWidth - width - gap)) + 'px';
}

function imagePillAt(event) {
  if (event.target !== $('input')) return event.target.closest('.image-pill[data-src]');
  // Hit-test the marks through the textarea so clicks and selection still belong to the native editor.
  return [...document.querySelectorAll('.marks .image-token[data-src]')].find(pill =>
    [...pill.getClientRects()].some(box => event.clientX >= box.left && event.clientX <= box.right &&
      event.clientY >= box.top && event.clientY <= box.bottom));
}

imageHover.addEventListener('load', placeImageHover);
document.addEventListener('pointermove', event => {
  if (event.pointerType === 'touch' || event.buttons || !$('preview').hidden) return;
  const pill = imagePillAt(event) || null;
  if (pill === hoveredImage) return;
  hideImageHover();
  if (!pill) return;
  hoveredImage = pill;
  const src = pill.dataset.src;
  if (imageHover.getAttribute('src') !== src) imageHover.src = src;
  if (imageHover.complete) placeImageHover();
});
document.addEventListener('pointerout', event => { if (!event.relatedTarget) hideImageHover(); });
for (const event of ['pointerdown', 'keydown', 'scroll']) document.addEventListener(event, hideImageHover, true);
for (const event of ['blur', 'resize']) window.addEventListener(event, hideImageHover);

export function preview(source) {
  hideImageHover();
  const overlay = $('preview');
  overlay.querySelector('img').src = source;
  // A close still running is dropped, or its end would hide the popup just opened.
  if (overlay.closing) overlay.getAnimations({ subtree: true }).forEach(motion => motion.cancel());
  overlay.closing = null;
  overlay.classList.remove('closing');
  overlay.hidden = false;
  zoomPop(overlay.querySelector('.glass'), overlay.querySelector('.veil'), true);
}

// `/preview`: the last picture of the conversation, false when there is none (the core says so).
export function previewLast() {
  for (let at = shared.ids.length - 1; at >= 0; at--) {
    const row = data.get(shared.ids[at]);
    if (!row || row.kind !== 'user') continue;
    const sources = row.items.flatMap(item => (item.content || [])
      .filter(part => part.type === 'pictures').flatMap(part => part.pictures.filter(picture => picture.src).map(picture => picture.src)));
    if (!sources.length) continue;
    preview(sources[sources.length - 1]);
    return true;
  }
  return false;
}

// Closing, it lets clicks through to the transcript, so an image card clicked again during the fade opens it again.
export function closePreview() {
  const overlay = $('preview');
  if (overlay.closing) return;
  overlay.classList.add('closing');
  const closing = zoomPop(overlay.querySelector('.glass'), overlay.querySelector('.veil'), false).then(() => {
    if (overlay.closing !== closing) return;
    overlay.hidden = true;
    overlay.classList.remove('closing');
    overlay.closing = null;
  }, () => {});
  overlay.closing = closing;
}

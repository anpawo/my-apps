// The window has no title bar: a press on the page's top band, off any control or text, moves the window as the bar did.
import { post } from './chrome/parts.js';

// As tall as the title bar it replaces.
const DRAG_BAND_PX = 28;
const NOT_A_HANDLE = 'button, a, input, textarea, select, label, summary, li, [contenteditable], [role], [tabindex], #rows > *, #find, #preview';

document.addEventListener('mousedown', event => {
  if (event.button !== 0 || event.clientY >= DRAG_BAND_PX || event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return;
  if (!(event.target instanceof Element) || event.target.closest(NOT_A_HANDLE)) return;
  event.preventDefault();
  post({ type: 'dragWindow' });
});

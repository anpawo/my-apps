// The elements of the transcript and the word to the app.

import { $ } from '../dom.js';

export const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');
// Every message also goes out as a DOM event, which a windowless test listens to: window.ipc cannot be wrapped.
export const post = message => {
  document.dispatchEvent(new CustomEvent('vcx:post', { detail: message }));
  window.ipc.postMessage(JSON.stringify(message));
};
export const transcript = $('transcript');
export const list = $('rows');

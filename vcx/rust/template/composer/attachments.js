// Pictures, files and long pastes: attached, stepped over and deleted whole.

import { input, post } from './layout.js';
import { imageChipToken, insert, mentionToken, nextNumber, pasteToken, placed, replace } from './text.js';
import { chips, shared } from './state.js';

// A pasted text this long folds into a chip.
const PASTE_FOLD_CHARACTERS = 20;
const IMAGE_MAX_BYTES = 32 * 1024 * 1024;
const previews = new Map();
let imageSerial = 0;

// Tab right after a folded paste puts its text back in its place, without the line break a copied line ends on:
// it would leave the caret on a new empty line.
export function unfold() {
  const caret = input.selectionStart;
  if (caret !== input.selectionEnd) return false;
  const before = input.value.slice(0, caret);
  for (const [token, chip] of chips) {
    // The space a fold puts after its token goes back with it.
    const folded = before.endsWith(`${token} `) ? `${token} ` : token;
    if (chip.kind === 'paste' && before.endsWith(folded)) {
      replace(caret - folded.length, caret, chip.text.replace(/[\r\n]+$/, ''));
      return true;
    }
  }
  return false;
}

function fold(text) {
  const number = nextNumber('paste');
  chips.set(pasteToken(number), { kind: 'paste', text, number });
  replace(input.selectionStart, input.selectionEnd, `${pasteToken(number)} `);
}

const isAttachment = ({ chip }) => chip.kind === 'image' || chip.kind === 'paste';

// The caret never stands inside an attachment token. A key steps it over the token the way it moved; a click puts it
// at the nearest edge, and a selection grows to take the whole token.
let selectionWas = [0, 0];

export function stepOverAttachments() {
  if (document.activeElement !== input) return;
  const attachments = placed().filter(isAttachment);
  const edge = (at, was, still) => {
    const place = attachments.find(place => at > place.at && at < place.at + place.token.length);
    if (!place) return at;
    const after = place.at + place.token.length;
    if (!shared.pointing && was <= place.at) return after;
    if (!shared.pointing && was >= after) return place.at;
    return still === 'nearest' ? (at - place.at < after - at ? place.at : after) : still === 'start' ? place.at : after;
  };
  const { selectionStart: start, selectionEnd: end, selectionDirection: direction } = input;
  const caret = start === end && edge(start, selectionWas[0], 'nearest');
  const [from, to] = start === end ? [caret, caret] : [edge(start, selectionWas[0], 'start'), edge(end, selectionWas[1], 'end')];
  selectionWas = [from, to];
  if (from !== start || to !== end) input.setSelectionRange(from, to, direction);
}

// A word deletion takes the blanks between the caret and the token with it, as it does around a word.
export function deleteAttachmentBefore(word) {
  const caret = input.selectionStart;
  if (caret !== input.selectionEnd) return false;
  const end = word ? input.value.slice(0, caret).trimEnd().length : caret;
  const place = placed().find(place => isAttachment(place) && place.at + place.token.length === end);
  if (!place) return false;
  replace(place.at, caret, '');
  return true;
}

export function deleteAttachmentAfter() {
  const caret = input.selectionStart;
  if (caret !== input.selectionEnd) return false;
  const start = input.value.length - input.value.slice(caret).trimStart().length;
  const place = placed().find(place => isAttachment(place) && place.at === start);
  if (!place) return false;
  replace(caret, place.at + place.token.length, '');
  return true;
}

export function paste(event) {
  const data = event.clipboardData;
  if (!data) return;
  const images = [...data.files].filter(file => file.type.startsWith('image/'));
  if (images.length > 0) {
    event.preventDefault();
    images.forEach(attachImage);
    return;
  }
  const text = data.getData('text/plain');
  if (text.length >= PASTE_FOLD_CHARACTERS && text.trim()) {
    event.preventDefault();
    fold(text);
  }
}

// The page cannot name a file on disk: the core writes the image and hands back its path in an `attach` message.
function attachImage(file) {
  if (file.size > IMAGE_MAX_BYTES) return;
  const reader = new FileReader();
  reader.addEventListener('load', () => {
    const url = String(reader.result);
    imageSerial += 1;
    previews.set(imageSerial, url);
    post({ type: 'image', id: imageSerial, name: file.name || 'image.png', data: url.slice(url.indexOf(',') + 1) });
  });
  reader.readAsDataURL(file);
}

export function attach(items) {
  for (const item of items || []) {
    if (!item || typeof item.path !== 'string') continue;
    if (item.kind === 'image') {
      const number = nextNumber('image');
      const token = imageChipToken(number);
      chips.set(token, { kind: 'image', path: item.path, number, preview: previews.get(item.id) || item.src });
      previews.delete(item.id);
      insert(`${token} `);
    } else {
      const folder = item.kind === 'folder';
      const token = mentionToken(item.relative || item.path, folder);
      chips.set(token, { kind: folder ? 'folder' : 'file', path: item.path });
      insert(`${token} `);
    }
  }
}

// Image data dragged in with no file (a picture from a browser) reaches the page, not the core, which takes file paths
// only: it becomes a picture chip, as a pasted image does.
const draggedImages = event => [...((event.dataTransfer && event.dataTransfer.files) || [])].filter(file => file.type.startsWith('image/'));
addEventListener('dragover', event => {
  if (event.dataTransfer && [...event.dataTransfer.types].includes('Files')) event.preventDefault();
});
addEventListener('drop', event => {
  const images = draggedImages(event);
  if (!images.length) return;
  event.preventDefault();
  images.forEach(attachImage);
  input.focus();
});

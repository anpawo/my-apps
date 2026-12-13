// The text of the draft and the tokens that stand for its attachments: read, changed, saved and put back.

import { input, post } from './layout.js';
import { refresh } from './drawing.js';
import { chips, shared } from './state.js';

const DRAFT_SAVE_DELAY_MS = 250;
export let applying = false;
export const imageToken = number => `[Image #${number}]`;
// Shown without brackets, the underline marks them; a no-break space keeps each one on a line and apart from typed text.
export const imageChipToken = number => `Image\u00a0#${number}`;
export const pasteToken = number => `Paste\u00a0#${number}`;
export const mentionToken = (path, folder) => {
  const shown = folder && !path.endsWith('/') ? `${path}/` : path;
  return /\s/.test(shown) ? `@"${shown}"` : `@${shown}`;
};

// Each place a chip's token stands in the text, in order; a token typed over or cut in half is plain text again.
export function placed(text = input.value) {
  const found = [];
  for (const [token, chip] of chips) {
    for (let at = text.indexOf(token); at >= 0; at = text.indexOf(token, at + token.length)) found.push({ at, token, chip });
  }
  found.sort((a, b) => a.at - b.at);
  let reached = 0;
  return found.filter(place => place.at >= reached && (reached = place.at + place.token.length));
}

export function nextNumber(kind) {
  let highest = 0;
  for (const chip of chips.values()) if (chip.kind === kind) highest = Math.max(highest, chip.number || 0);
  return highest + 1;
}

// The draft as the worker keeps it: text, local images, folded pastes.
export function pieces() {
  const text = input.value;
  const out = [];
  const add = piece => {
    const last = out[out.length - 1];
    if (piece.type === 'text' && !piece.attachment && last && last.type === 'text' && !last.attachment) last.text += piece.text;
    else if (piece.type !== 'text' || piece.text) out.push(piece);
  };
  let at = 0;
  for (const place of placed(text)) {
    add({ type: 'text', text: text.slice(at, place.at) });
    const { chip } = place;
    if (chip.kind === 'image') add({ type: 'localImage', path: chip.path });
    else if (chip.kind === 'paste') add({ type: 'paste', text: chip.text, number: chip.number });
    else add({ type: 'text', text: place.token, attachment: chip.kind, path: chip.path });
    at = place.at + place.token.length;
  }
  add({ type: 'text', text: text.slice(at) });
  return out;
}

// What is sent: a folded paste goes as its text, an image as "[Image #N]" numbered by its place.
export function message() {
  let text = '';
  const images = [];
  for (const piece of pieces()) {
    if (piece.type === 'localImage') {
      images.push(piece.path);
      text += imageToken(images.length);
    } else text += piece.text;
  }
  return { text: text.trim(), images };
}

export function restore(draft) {
  chips.clear();
  let text = '';
  let images = 0;
  for (const piece of draft || []) {
    if (piece.type === 'localImage' || (piece.path && typeof piece.text !== 'string')) {
      images += 1;
      const token = imageChipToken(images);
      chips.set(token, { kind: 'image', path: piece.path, number: images, preview: piece.src });
      text += token;
    } else if (piece.type === 'paste' && typeof piece.text === 'string') {
      const number = piece.number || nextNumber('paste');
      chips.set(pasteToken(number), { kind: 'paste', text: piece.text, number });
      text += pasteToken(number);
    } else if (typeof piece.text === 'string') {
      if (piece.attachment && piece.path) chips.set(piece.text, { kind: piece.attachment, path: piece.path });
      text += piece.text;
    }
  }
  return text;
}

// Through the editing commands, so ⌘Z takes it back like typing; `applying` keeps it from counting as his edit.
export function replace(start, end, text) {
  input.focus();
  input.setSelectionRange(start, end);
  applying = true;
  const done = text ? document.execCommand('insertText', false, text) : start === end || document.execCommand('delete');
  applying = false;
  if (!done) input.setRangeText(text, start, end, 'end');
  edited();
}

export function setText(text) {
  replace(0, input.value.length, text);
}

export function insert(text) {
  const before = input.value.slice(0, input.selectionStart);
  replace(input.selectionStart, input.selectionEnd, (before && !/\s$/.test(before) ? ' ' : '') + text);
}

export function edited() {
  shared.canRestoreSelection = false;
  shared.generation += 1;
  clearTimeout(shared.saveTimer);
  shared.saveTimer = setTimeout(save, DRAFT_SAVE_DELAY_MS);
  refresh();
}

export function save() {
  clearTimeout(shared.saveTimer);
  shared.saveTimer = 0;
  post({ type: 'draft', draft: shared.savedDraft ? shared.savedDraft.pieces : pieces(), generation: shared.generation });
}

// A chip keeps even an empty draft, so Escape clears its command.
export function showCommands(text, keepEmpty = false) {
  if (!shared.savedDraft && (keepEmpty || input.value !== '')) shared.savedDraft = { text: input.value, chips: [...chips], pieces: pieces() };
  setText(text);
}

export function putBackDraft(typed = '') {
  if (!shared.savedDraft) return false;
  const { text, chips: kept } = shared.savedDraft;
  shared.savedDraft = null;
  for (const [token, chip] of kept) chips.set(token, chip);
  setText(text && typed ? `${text}\n${typed}` : text || typed);
  return true;
}

export function removeToken(token) {
  const at = input.value.indexOf(token);
  if (at < 0) return;
  const end = at + token.length + (input.value[at + token.length] === ' ' ? 1 : 0);
  replace(at, end, '');
}

// The word ending at the caret that starts with `sign`, at the start of the text or after a blank.
export function caretWord(sign) {
  const text = input.value;
  const caret = input.selectionEnd;
  if (input.selectionStart !== caret || (caret < text.length && !/\s/.test(text[caret]))) return null;
  let start = caret;
  while (start > 0 && !/\s/.test(text[start - 1])) start -= 1;
  if (start === caret || text[start] !== sign) return null;
  return { start, end: caret, word: text.slice(start, caret) };
}

export const flushDraft = () => shared.saveTimer && save();
window.addEventListener('pagehide', flushDraft);

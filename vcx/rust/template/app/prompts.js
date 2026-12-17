// His own messages: their text, pictures and pastes.

import { make } from '../dom.js';
import { FOLDED_QUESTION_LINES } from './state.js';

// Below this many characters on so few lines, a question cannot be that tall: it is not measured.
const SHORT_QUESTION_CHARACTERS = 150;
// A thumbnail trims a screenshot's shadow: the picture is cut to its pixels at least this opaque.
const OPAQUE_ALPHA = 230;
const THUMBNAIL_PX = 360;
// draft.js puts these blocks ahead of his message for the agent; the bubble shows what he typed.
const DRAFT_NOTES = /^(?:\s*<draft-(edits|sent)>[\s\S]*?<\/draft-\1>)+\s*/;
const PHOTO = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2.5"/><circle cx="9" cy="10" r="1.8"/><path d="m21 16-5-5-9 9"/></svg>';

function needsQuestionMeasurement(text) {
  if (text.length > SHORT_QUESTION_CHARACTERS) return true;
  let newline = -1;
  for (let count = 0; count < Math.floor(FOLDED_QUESTION_LINES); count++) {
    newline = text.indexOf('\n', newline + 1);
    if (newline === -1) return false;
  }
  return true;
}

// A patch redraws every row it names: a short question whose text did not change keeps its node as it is.
export function canKeepShortQuestion(node, row) {
  if (row.items.length !== 1) return false;
  const item = row.items[0];
  const parts = item.content;
  if (item.from || item.queued ||
      (parts && (parts.length !== 1 || parts[0].type !== 'text'))) return false;

  const typed = parts ? parts[0].text : item.text || '';
  if (typeof typed !== 'string') return false;
  const text = typed.replace(DRAFT_NOTES, '');
  if (needsQuestionMeasurement(text)) return false;

  const column = node.firstChild;
  const bubble = column?.firstChild;
  const message = bubble?.firstChild;
  const leaf = message?.firstChild;
  return column?.className === 'question' && column === node.lastChild &&
    bubble?.className === 'bubble' && bubble === column.lastChild &&
    !bubble.hasAttribute('data-measure') &&
    message?.className === 'message' && message.dataset.find === String(item.id) &&
    leaf?.nodeType === Node.TEXT_NODE && leaf === message.lastChild && leaf.data === text;
}

export function userItem(item) {
  const bubble = make('div', item.from ? 'bubble from-agent' : 'bubble');
  if (item.queued) bubble.classList.add('queued');
  if (item.from) bubble.append(make('span', 'from', `from ${item.from}`));
  const message = make('div', 'message');
  message.dataset.find = item.id;
  const parts = userParts(item);
  for (const part of parts) {
    message.append(typeof part === 'string' ? part : part.type === 'paste' ? pastePill(part) : picturePill(part));
  }
  bubble.append(message);
  // A paste is drawn open: its text, not its title, makes the question tall.
  const shown = parts.map(part => typeof part === 'string' ? part : part.type === 'paste' ? part.text : part.title);
  if (needsQuestionMeasurement(shown.join(''))) bubble.dataset.measure = 'true';
  const column = make('div', 'question');
  column.append(bubble);
  if (item.queued) column.append(queuedHint());
  return column;
}

function queuedHint() {
  const hint = make('p', 'unread', 'Not read yet');
  hint.append(make('kbd', 'apart', '↑'), 'edit', make('kbd', 'apart', '⇧'), make('kbd', '', '↩'), 'send now');
  return hint;
}

function userParts(item) {
  const parts = (item.content || [{ type: 'text', text: item.text || '' }])
    .map(part => part.type === 'text' && typeof part.text === 'string' ? { ...part, text: part.text.replace(DRAFT_NOTES, '') } : part);
  const named = new Map(parts.flatMap(part => part.pictures || []).map(picture => ['[' + picture.title + ']', picture]));
  const result = parts.flatMap(part => {
    if (part.type !== 'text') return [part];
    if (!named.size) return [part.text];
    let start = 0;
    const inline = [];
    for (const match of part.text.matchAll(/\[Image #\d+\]/g)) {
      const picture = named.get(match[0]);
      if (!picture) continue;
      named.delete(match[0]);
      inline.push(part.text.slice(start, match.index), picture);
      start = match.index + match[0].length;
    }
    return [...inline, part.text.slice(start)];
  });
  return result.flatMap(part => part.type === 'pictures' ? part.pictures.filter(picture => named.has('[' + picture.title + ']')) : [part]);
}

function picturePill(picture) {
  const button = make('button', 'picture attachment-pill image-pill');
  button.type = 'button';
  if (picture.src) {
    button.dataset.src = picture.src;
    const image = make('img');
    image.alt = '';
    image.addEventListener('error', () => image.replaceWith(missingPicture()), { once: true });
    image.addEventListener('load', () => trimShadow(image), { once: true });
    image.src = picture.src;
    button.append(image);
  } else {
    button.append(missingPicture());
    button.disabled = true;
  }
  button.append(picture.title);
  return button;
}

function pastePill(part) {
  const details = make('details', 'paste-attachment');
  details.open = true;
  details.append(make('summary', 'attachment-pill paste-pill', part.title), make('span', 'paste-text', part.text.replace(/[\r\n]+$/, '')));
  return details;
}

function missingPicture() {
  const missing = make('span', 'missing');
  missing.innerHTML = PHOTO;
  return missing;
}

// A screenshot's transparent shadow margin is cut away, so the card shows the window itself.
function trimShadow(image) {
  const scale = Math.min(1, THUMBNAIL_PX / Math.max(image.naturalWidth, image.naturalHeight));
  const width = Math.max(1, Math.round(image.naturalWidth * scale)), height = Math.max(1, Math.round(image.naturalHeight * scale));
  const canvas = document.createElement('canvas');
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext('2d', { willReadFrequently: true });
  context.drawImage(image, 0, 0, width, height);
  let pixels;
  try { pixels = context.getImageData(0, 0, width, height).data; } catch { return; }
  let left = width, right = -1, top = height, bottom = -1;
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      if (pixels[(y * width + x) * 4 + 3] < OPAQUE_ALPHA) continue;
      if (x < left) left = x;
      if (x > right) right = x;
      if (y < top) top = y;
      if (y > bottom) bottom = y;
    }
  }
  if (right < 0 || (left === 0 && top === 0 && right === width - 1 && bottom === height - 1)) return;
  const crop = document.createElement('canvas');
  crop.width = right - left + 1;
  crop.height = bottom - top + 1;
  crop.getContext('2d').drawImage(canvas, left, top, crop.width, crop.height, 0, 0, crop.width, crop.height);
  image.src = crop.toDataURL();
}

export function questionText(item) {
  return userParts(item).map(part => typeof part === 'string' ? part : part.title + (part.text || '')).join('');
}

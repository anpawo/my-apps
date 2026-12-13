// What is drawn around the text: its height, the marks, the pictures, the pills and the Send button.

import { $, make } from '../dom.js';
import { icon, input, marks, pictures, strip } from './layout.js';
import { placed, removeToken } from './text.js';
import { catalog } from './commands.js';
import { updatePalette } from './palette.js';
import { REPLY_COMMAND, shared } from './state.js';

// The text: 24 pt for one line, at most 150 pt before it scrolls.
const INPUT_MAX_HEIGHT_PX = 150;
const PICTURES_SHOW_MS = 250;

// A "/" word not inside a path or a URL.
const COMMAND_WORD = /(?<![\w/:.\-])\/([\w\-]+(?::[\w\-]+)*)(?![\w/\-]|[.:]\w)/g;

// ---- Effect: text area that grows. Copy from here ----
// The text area takes its text's height on each input: measured at no height, then eased from the old one. Past
// INPUT_MAX_HEIGHT_PX it stops growing and scrolls.
function grow(instant = false) {
  // Measuring at no height lets the transcript grow for one layout, and WebKit clamps its scroll there: kept as it was.
  const transcript = document.getElementById('transcript'), scrolled = transcript.scrollTop;
  const was = instant ? '' : input.style.height;
  input.style.transition = 'none';
  input.style.height = '0';
  const full = input.scrollHeight + input.offsetHeight - input.clientHeight;
  const tall = `${Math.min(full, INPUT_MAX_HEIGHT_PX)}px`;
  input.style.height = was || tall;
  void input.offsetHeight;
  transcript.scrollTop = scrolled;
  input.style.transition = '';
  input.style.height = tall;
  input.style.overflowY = full > INPUT_MAX_HEIGHT_PX ? 'auto' : 'hidden';
}
// ---- End of effect ----

export function refresh(instant = false) {
  grow(instant);
  drawStrip();
  drawMarks();
  drawPictures();
  dimSend();
  updatePalette();
}

// Every command's name and insert without its "/", terminal ones aside.
function commandWords() {
  const words = new Set();
  for (const command of catalog()) {
    if (String(command.source || '').endsWith(' terminal')) continue;
    for (const name of [command.name, command.insert.trim()]) if (name.startsWith('/')) words.add(name.slice(1));
  }
  return words;
}

// A "/word" naming a command takes the purple tint while typed, the grey chip once a blank follows it;
// drawn on the layer under the text, never stored in it.
function drawMarks() {
  const text = input.value;
  const words = text.includes('/') ? commandWords() : null;
  // An image's or a paste's token stays plain text, underlined here; an image's span is also what the hover preview
  // (app.js) hit-tests.
  const spans = placed(text).filter(({ chip }) => chip.kind === 'image' || chip.kind === 'paste').map(({ at, token, chip }) => {
    const node = make('span', `${chip.kind}-token`, token);
    if (chip.preview) node.dataset.src = chip.preview;
    return { at, end: at + token.length, node };
  });
  for (const match of words ? text.matchAll(COMMAND_WORD) : []) {
    if (!words.has(match[1])) continue;
    const end = match.index + match[0].length;
    spans.push({ at: match.index, end, node: make('span', /\s/.test(text[end] || '') ? 'locked' : 'command', match[0]) });
  }
  const nodes = [];
  let at = 0;
  for (const span of spans.sort((a, b) => a.at - b.at)) {
    nodes.push(text.slice(at, span.at), span.node);
    at = span.end;
  }
  // A text ending on a new line needs one more line under it, as the text area draws one.
  nodes.push(`${text.slice(at)}\n`);
  marks.replaceChildren(...nodes);
  marks.scrollTop = input.scrollTop;
}

// The draft's pictures as cards, in their order in the text; a click previews one.
function drawPictures() {
  const shown = placed().filter(place => place.chip.kind === 'image');
  const key = shown.map(place => `${place.chip.path}\n${place.chip.preview ? 1 : 0}`).join('\n');
  if (key === pictures.dataset.key) return;
  const appearing = pictures.hidden && shown.length > 0;
  pictures.dataset.key = key;
  pictures.replaceChildren(...shown.map((place, index) => {
    const button = make('button', 'picture');
    button.type = 'button';
    button.addEventListener('mousedown', event => event.preventDefault());
    if (place.chip.preview) {
      button.dataset.src = place.chip.preview;
      const image = make('img');
      image.alt = '';
      image.src = place.chip.preview;
      button.append(image);
    } else button.append(make('span', 'missing', '?'));
    const words = make('span', 'words');
    words.append(make('span', 'name', `Image #${index + 1}`), make('span', 'hint', 'Click to preview'));
    const expand = icon('M15 3h6v6', 'M9 21H3v-6', 'M21 3l-7 7', 'M3 21l7-7');
    expand.classList.add('expand');
    button.append(words, expand);
    return button;
  }));
  pictures.hidden = shown.length === 0;
  if (appearing && !window.matchMedia('(prefers-reduced-motion: reduce)').matches) {
    pictures.animate({ opacity: [0, 1], translate: ['0 12px', '0 0'] }, { duration: PICTURES_SHOW_MS, easing: 'ease-out' });
  }
}

// The session cannot take a message, a command aside.
export function blocked() {
  return (!input.value.startsWith('/') || REPLY_COMMAND.test(input.value)) && (!shared.meta.ready || Boolean(shared.meta.changing));
}

export function dimSend() {
  $('send').classList.toggle('dim', blocked());
  $('send').setAttribute('aria-disabled', String(blocked()));
}

function chipLabel(place, images) {
  const { chip } = place;
  const name = (chip.path || '').replace(/\/$/, '').split('/').pop();
  if (chip.kind === 'image') return `Image #${images} · ${name}`;
  if (chip.kind === 'paste') {
    const lines = chip.text.split('\n').length;
    return `Paste #${chip.number} · ${lines > 1 ? `${lines} lines` : `${chip.text.length} characters`}`;
  }
  return chip.kind === 'folder' ? `${name}/` : name;
}

function chipNode(place, images) {
  const { chip, token } = place;
  const node = make('span', `attachment ${chip.kind}`);
  node.dataset.token = token;
  if (chip.preview) {
    const picture = make('img');
    picture.src = chip.preview;
    picture.alt = '';
    node.append(picture);
  }
  const label = chipLabel(place, images);
  node.append(make('span', 'attachment-label', label));
  const remove = make('button', 'attachment-remove');
  remove.append(icon('M18 6 6 18', 'm6 6 12 12'));
  remove.type = 'button';
  remove.setAttribute('aria-label', `Remove ${label}`);
  remove.addEventListener('mousedown', event => event.preventDefault());
  remove.addEventListener('click', () => removeToken(token));
  node.append(remove);
  return node;
}

function drawStrip() {
  const seen = new Set();
  const shown = placed().filter(place => !seen.has(place.token) && seen.add(place.token));
  const key = shown.map(place => place.token).join('\n');
  if (key === strip.dataset.key) return;
  strip.dataset.key = key;
  // A pill whose token and label stay is kept, so the packing glides it rather than growing it in again.
  const kept = new Map([...strip.children].map(node => [`${node.dataset.token}\n${node.querySelector('.attachment-label').textContent}`, node]));
  let images = 0;
  const nodes = shown.map(place => {
    if (place.chip.kind === 'image') images += 1;
    const node = chipNode(place, images);
    return kept.get(`${place.token}\n${node.querySelector('.attachment-label').textContent}`) || node;
  });
  strip.hidden = shown.length === 0;
  strip.replaceChildren(...nodes);
}

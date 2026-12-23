// The list over the composer: commands, files and saved conversations.

import { $, make } from '../dom.js';
import { form, list, panel, post } from './layout.js';
import { caretWord, mentionToken, replace } from './text.js';
import { commandAt, commandOptions } from './commands.js';
import { submit } from './sending.js';
import { chips, palette, RESUME_COMMAND } from './state.js';

// The palette's list: eight rows as the opener's, and 90 pt short of the transcript's height.
const PALETTE_LIST_MAX_PX = 308;
const PALETTE_LIST_MIN_PX = 40;
const PALETTE_LIST_MARGIN_PX = 90;
// It answers a key, so it is there at once: a short rise as it fades in.
const PALETTE_OPEN_MS = 140;
const PALETTE_OPEN_RISE_PX = 8;
// Their values run as soon as they are chosen; the others go into the composer to be read before Return.
const RUN_AT_ONCE = ['/model ', '/provider ', '/perms ', '/resume '];
let fileSerial = 0;
let savedQuery = '';

function openPalette(kind, place, options, key) {
  const fresh = key !== palette.key || kind !== palette.kind;
  Object.assign(palette, { kind, key, start: place.start, end: place.end, query: place.query || '', whole: Boolean(place.whole), options });
  if (fresh) {
    palette.home = Math.max(0, options.findIndex(option => option.current));
    palette.selected = palette.home;
  }
  palette.selected = Math.min(palette.selected, Math.max(0, options.length - 1));
  drawPalette();
}

export function closePalette() {
  palette.kind = '';
  palette.key = '';
  panel.getAnimations().forEach(motion => motion.cancel());
  panel.classList.remove('open');
  form.removeAttribute('aria-expanded');
}

// `meta.recent` holds the newest conversations; the worker swaps in the matches among all of them, filtered in
// memory, so each key goes at once.
function searchSaved(query) {
  if (query === savedQuery) return;
  savedQuery = query;
  post({ type: 'searchSaved', query });
}

export function updatePalette() {
  const command = commandAt();
  const resuming = command?.query.match(RESUME_COMMAND);
  if (resuming) searchSaved(resuming[1]);
  if (command) {
    const key = `/${command.query}`;
    const options = commandOptions(command.query);
    // The resume list stays open with no match: it is the search he is typing.
    const empty = (command.query.includes(' ') || !command.whole) && options.length === 0 && !resuming;
    if (key === palette.dismissed || empty) return closePalette();
    palette.dismissed = '';
    return openPalette('command', command, options, key);
  }
  const mention = caretWord('@');
  if (mention) {
    const key = mention.word;
    if (key === palette.dismissed) return closePalette();
    palette.dismissed = '';
    if (key !== palette.key) {
      fileSerial += 1;
      post({ type: 'files', id: fileSerial, query: mention.word.slice(1) });
    }
    return openPalette('file', { start: mention.start, end: mention.end, query: mention.word }, key === palette.key ? palette.options : [], key);
  }
  palette.dismissed = '';
  closePalette();
}

function drawPalette() {
  const files = palette.kind === 'file';
  const resuming = palette.kind === 'command' && RESUME_COMMAND.test(palette.query);
  panel.setAttribute('aria-label', files ? 'Files' : resuming ? 'Conversations' : 'Commands');
  const transcript = $('transcript');
  if (transcript) panel.style.setProperty('--list-max', `${Math.max(PALETTE_LIST_MIN_PX, Math.min(PALETTE_LIST_MAX_PX, transcript.clientHeight - PALETTE_LIST_MARGIN_PX))}px`);
  list.replaceChildren(...palette.options.flatMap((option, index) => {
    const row = make('div', `palette-option${option.detail ? '' : ' bare'}${option.whole ? ' whole' : ''}`);
    row.setAttribute('role', 'option');
    const text = make('div', 'palette-option-text');
    text.append(make('div', 'palette-option-name', option.name));
    if (option.detail) text.append(make('div', 'palette-option-detail', option.detail));
    row.append(text);
    if (files && option.source) row.append(make('span', 'palette-option-source', option.source));
    row.addEventListener('mousedown', event => event.preventDefault());
    row.addEventListener('click', () => choose(option));
    return index > 0 && !option.detail ? [make('div', 'palette-divider'), row] : [row];
  }));
  if (palette.options.length === 0) list.append(make('div', 'palette-option-none', files ? 'Looking for files…' : resuming ? 'No conversation holds these words' : 'No matching commands'));
  if (!panel.classList.contains('open')) {
    panel.classList.add('open');
    const calm = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    if (!calm) panel.animate({ opacity: [0, 1], translate: [`0 ${PALETTE_OPEN_RISE_PX}px`, '0 0'] }, { duration: PALETTE_OPEN_MS, easing: 'ease-out' });
  }
  form.setAttribute('aria-expanded', 'true');
  select();
}

// Only the marks move: the rows stay, so holding an arrow draws no list again.
function select() {
  list.querySelectorAll('.palette-option').forEach((row, index) => {
    const selected = index === palette.selected;
    row.classList.toggle('selected', selected);
    row.setAttribute('aria-selected', String(selected));
    if (selected) row.scrollIntoView({ block: 'nearest' });
  });
}

export function move(direction) {
  if (palette.options.length === 0) return;
  palette.selected = (palette.selected + direction + palette.options.length) % palette.options.length;
  select();
}

export function choose(option) {
  if (!option) return;
  if (palette.kind === 'file') return chooseFile(option);
  const value = option.insert.trim();
  replace(palette.start, palette.end, option.insert);
  if (option.run || (value.includes(' ') && !option.insert.endsWith(' ') && RUN_AT_ONCE.some(verb => value.startsWith(verb)))) submit();
}

function chooseFile(option) {
  const token = mentionToken(option.path, option.folder);
  chips.set(token, { kind: option.folder ? 'folder' : 'file', path: option.absolute || option.path });
  palette.dismissed = '';
  replace(palette.start, palette.end, `${token} `);
}

// Return with the list open runs the command written in full, or else completes the highlighted one.
export function enterInPalette() {
  const highlighted = palette.options[palette.selected];
  if (palette.kind === 'file') return choose(highlighted);
  const typed = palette.query.trim();
  const exact = option => option.name.toLowerCase() === typed.toLowerCase() || option.insert.trim() === typed;
  // A skill with preset options typed in full opens them instead of running bare.
  const named = exact(highlighted) ? highlighted : palette.selected === palette.home && palette.options.find(exact);
  if (named && (named.options || []).length && !typed.includes(' ')) return choose(named);
  if (exact(highlighted) || (palette.selected === palette.home && palette.options.some(exact))) return submit();
  choose(highlighted);
}

export function filesArrived(message) {
  if (palette.kind !== 'file' || message.id !== fileSerial) return;
  const options = (message.files || []).map(file => ({ name: file.folder ? `${file.path}/` : file.path, detail: '', source: file.folder ? 'folder' : '', path: file.path, absolute: file.absolute, folder: Boolean(file.folder) }));
  openPalette('file', palette, options, palette.key);
}

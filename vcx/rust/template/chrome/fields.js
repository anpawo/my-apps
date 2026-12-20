// The blocks, rows and buttons the settings tabs are made of.

import { $, make } from '../dom.js';
import { button, post } from './parts.js';
import { redrawSettings } from './settings.js';
import { READ_BACK_MS, REDUCED_MOTION_MS, sheet } from './state.js';

// A block's height easing from what it tells to what he can change, as the settings box's panes do.
const BLOCK_SWAP_MS = 200;
const ASK_POP_MS = 100;
const ASK_GAP_PX = 4;
const ASK_RISE_PX = 8;

// A block of the panel (WT-080): its name on a grey band, then what it holds; `side` goes on the band's right.
export function part(name, children, side) {
  const block = make('div', 'part');
  if (name) {
    const band = make('p', 'band');
    band.append(typeof name === 'string' ? make('span', '', name) : name);
    if (side) band.append(typeof side === 'string' ? make('span', 'band-side', side) : side);
    block.append(band);
  }
  const body = make('div', 'part-body');
  body.append(...children);
  block.append(body);
  return block;
}

// A settings click runs its command behind the sheet, which stays open: nothing goes through the composer.
export function act(text) {
  post({ type: 'command', text });
  setTimeout(() => post({ type: 'settings' }), READ_BACK_MS);
}

// The name on the left, the value on the right. This one only tells.
export function fact(name, value, code = false) {
  const row = make('div', 'fact still');
  row.append(make('span', 'key', name), make('span', code ? 'val code' : 'val', value));
  return row;
}

// A setting with few values, each `[label, chosen, command]`: the model picker's chips on the row's right, the one in
// use pressed, a click on another runs its command.
export function options(name, list) {
  const row = make('div', 'fact still'), group = make('div', 'choices');
  group.role = 'group';
  group.ariaLabel = name;
  group.append(...list.map(([label, chosen, text]) => {
    const node = button('choice', label, () => chosen || act(text));
    node.setAttribute('aria-pressed', String(chosen));
    return node;
  }));
  row.append(make('span', 'key', name), group);
  return row;
}

// A setting he types: Return or the button runs what `command` makes of the text (nothing: the text is not sent).
// A secret shows as dots and leaves the field once sent.
export function entry(name, { value = '', placeholder = '', verb = 'Set', secret = false }, command) {
  const row = make('label', 'fact still entry'), field = make('input', secret ? 'secret' : '');
  Object.assign(field, { type: 'text', value, placeholder, spellcheck: false, autocomplete: 'off' });
  const send = () => {
    const text = command(field.value.trim());
    if (!text) return;
    if (secret) field.value = '';
    field.blur();
    act(text);
  };
  field.addEventListener('keydown', event => event.key === 'Enter' && (event.preventDefault(), send()));
  row.append(make('span', 'key', name), field, button('choice', verb, send));
  return row;
}

export function capitalized(word) {
  return word ? word[0].toUpperCase() + word.slice(1) : '';
}

export function waiting(text) {
  return [part('', [make('p', 'none', text)])];
}

// A block he can change: a click anywhere on it swaps what it tells for what he can set or delete, and its band
// closes it again. The block eases to its new height instead of jumping.
export function block(id, name, side, told, edited) {
  const open = sheet.editing === id;
  const node = part(name, open ? edited : told, open ? 'Done' : side);
  const handle = open ? node.firstChild : node;
  node.dataset.block = id;
  node.classList.toggle('editing', open);
  handle.classList.add('opens');
  handle.role = 'button';
  handle.tabIndex = 0;
  handle.ariaExpanded = String(open);
  const flip = () => {
    const from = node.offsetHeight, still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    sheet.editing = open ? null : id;
    redrawSettings();
    const drawn = [...$('settings').querySelectorAll('.part')].find(shown => shown.dataset.block === id);
    if (!drawn) return;
    drawn.animate(still ? { opacity: [0, 1] } : { height: [`${from}px`, `${drawn.offsetHeight}px`] }, { duration: still ? REDUCED_MOTION_MS : BLOCK_SWAP_MS, easing: 'ease-out' });
    (drawn.matches('.opens') ? drawn : drawn.querySelector('.opens')).focus();
  };
  handle.addEventListener('click', flip);
  handle.addEventListener('keydown', event => event.target === handle && (event.key === 'Enter' || event.key === ' ') && (event.preventDefault(), flip()));
  return node;
}

export function removal(name, text) {
  const row = choice('Delete', name, () => askRemoval(row, name, text));
  row.classList.add('danger');
  return row;
}

// Deleting asks first, in a small popover under the row (the pill that asks before it is removed): Keep, Escape or a
// press outside leave it there, Delete runs `text`.
function askRemoval(row, name, text) {
  const ask = $('settings-ask'), at = row.getBoundingClientRect(), way = { duration: matchMedia('(prefers-reduced-motion: reduce)').matches ? 1 : ASK_POP_MS, easing: 'ease-out' };
  const outside = event => ask.contains(event.target) || close();
  const close = () => {
    if (!sheet.ask) return;
    sheet.ask = null;
    document.removeEventListener('pointerdown', outside, true);
    ask.animate({ opacity: [1, 0], scale: [1, 0.95] }, { ...way, fill: 'forwards' }).finished.then(fade => {
      ask.hidden = !sheet.ask;
      fade.cancel();
    });
  };
  const foot = make('div');
  foot.append(button('keep', 'Keep', close), button('drop', 'Delete', () => {
    close();
    act(text);
  }));
  ask.replaceChildren(make('p', '', `Delete ${name} from VCX?`), foot);
  ask.style.left = `${at.left}px`;
  ask.style.top = `${at.bottom + ASK_GAP_PX}px`;
  ask.hidden = false;
  sheet.ask = close;
  document.addEventListener('pointerdown', outside, true);
  ask.animate({ opacity: [0, 1], scale: [0.95, 1], translate: [`0 -${ASK_RISE_PX}px`, '0 0'] }, way);
  foot.firstChild.focus();
}

// A settings row whose click runs `run`, tinted under the pointer.
export function choice(name, value, run, code = false) {
  const node = make('div', 'fact');
  node.role = 'button';
  node.tabIndex = 0;
  node.append(make('span', 'key', name), make('span', code ? 'val code' : 'val', value));
  const fire = () => run();
  node.addEventListener('click', fire);
  node.addEventListener('keydown', event => (event.key === 'Enter' || event.key === ' ') && (event.preventDefault(), fire()));
  return node;
}

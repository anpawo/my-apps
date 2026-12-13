// The elements index.html does not carry: the marks under the text, the pictures, the pills' strip and the palette.

import { $, make } from '../dom.js';

export const post = message => window.ipc.postMessage(JSON.stringify(message));
export const form = $('composer');
export const input = $('input');
// Commands, paths and code are typed here: WebKit's smart quotes and corrections would change them.
input.spellcheck = false;
for (const [name, value] of [['autocorrect', 'off'], ['autocapitalize', 'off'], ['autocomplete', 'off']]) input.setAttribute(name, value);

// A 24-pixel icon of his templates' stroke set: `paths` are its SVG path data.
export function icon(...paths) {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 24 24');
  svg.setAttribute('aria-hidden', 'true');
  for (const d of paths) {
    const path = document.createElementNS('http://www.w3.org/2000/svg', 'path');
    path.setAttribute('d', d);
    svg.append(path);
  }
  return svg;
}

// Round buttons, white on blue: send an arrow, stop a filled square.
$('send').className = 'b';
$('send').append(icon('M12 19V5', 'm5 12 7-7 7 7'));
$('stop').className = 'b';
$('stop').append(icon('M6 4h12a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z'));
const field = make('div', 'field');
export const marks = make('div', 'marks');
marks.setAttribute('aria-hidden', 'true');
input.before(field);
field.append(marks, input);
export const pictures = make('div');
pictures.id = 'draft-pictures';
pictures.hidden = true;
form.before(pictures);

export const strip = make('div', 'attachments');
strip.id = 'attachments';
strip.hidden = true;
form.prepend(strip);
export const panel = make('div');
panel.id = 'palette';
panel.setAttribute('role', 'listbox');
export const list = make('div', 'palette-list');
const head = make('div', 'palette-head');
export const title = make('span', 'palette-title');
export const count = make('span', 'palette-count');
head.append(icon('M15 6v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3'), title, count, make('span', 'palette-esc', 'esc'));
const foot = make('div', 'palette-foot');
foot.append(make('kbd', '', '↑'), make('kbd', '', '↓'), make('span', '', 'navigate'), make('kbd', '', '↩'), make('span', '', 'select'), make('kbd', '', '⇥'), make('span', '', 'complete'));
panel.append(head, make('div', 'palette-sep'), list, make('div', 'palette-sep'), foot);
form.before(panel);

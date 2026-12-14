// The small pieces every part is built of.

import { make } from '../dom.js';

// The update chip cuts its words past this many characters.
const LONGEST_CHIP_WORDS = 40;
const ICONS = {
  // The recon dashboard's gear (lucide `Settings`).
  settings: '<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/>',
  copy: '<rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>',
  check: '<path d="M20 6 9 17l-5-5"/>',
  search: '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
  close: '<path d="M18 6 6 18M6 6l12 12"/>',
  warning: '<circle cx="12" cy="12" r="9"/><path d="M12 7v6m0 4h.01"/>',
  retry: '<path d="M3 11a9 9 0 1 1 2.5 7M3 4v7h7"/>',
  link: '<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>',
  sparkles: '<path d="M9.94 15.5A2 2 0 0 0 8.5 14.06l-6.13-1.58a.5.5 0 0 1 0-.96L8.5 9.94A2 2 0 0 0 9.94 8.5l1.58-6.13a.5.5 0 0 1 .96 0L14.06 8.5A2 2 0 0 0 15.5 9.94l6.13 1.58a.5.5 0 0 1 0 .96L15.5 14.06a2 2 0 0 0-1.44 1.44l-1.58 6.13a.5.5 0 0 1-.96 0z"/><path d="M20 3v4M22 5h-4M4 17v2M5 18H3"/>',
  command: '<path d="M15 6v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3"/>',
  server: '<rect width="20" height="8" x="2" y="2" rx="2"/><rect width="20" height="8" x="2" y="14" rx="2"/><path d="M6 6h.01M6 18h.01"/>',
  file: '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4M10 9H8M16 13H8M16 17H8"/>',
  terminal: '<path d="m4 17 6-6-6-6M12 19h8"/>',
  user: '<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>',
  cpu: '<rect width="16" height="16" x="4" y="4" rx="2"/><rect width="6" height="6" x="9" y="9" rx="1"/><path d="M15 2v2M15 20v2M2 15h2M2 9h2M20 15h2M20 9h2M9 2v2M9 20v2"/>',
  activity: '<path d="M22 12h-4l-3 9L9 3l-3 9H2"/>',
  order: '<path d="m3 16 4 4 4-4M7 20V4M21 8l-4-4-4 4M17 4v16"/>',
  grip: '<circle cx="9" cy="5" r="1.6"/><circle cx="9" cy="12" r="1.6"/><circle cx="9" cy="19" r="1.6"/><circle cx="15" cy="5" r="1.6"/><circle cx="15" cy="12" r="1.6"/><circle cx="15" cy="19" r="1.6"/>',
  keyboard: '<rect width="20" height="16" x="2" y="4" rx="2"/><path d="M6 8h.01M10 8h.01M14 8h.01M18 8h.01M8 12h.01M12 12h.01M16 12h.01M7 16h10"/>',
  brain: '<path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/><path d="M15 13a4.5 4.5 0 0 1-3-4 4.5 4.5 0 0 1-3 4"/>',
};
export const post = message => window.ipc.postMessage(JSON.stringify(message));

export function button(className, text, action) {
  const node = make('button', className, text);
  node.type = 'button';
  node.addEventListener('click', event => {
    event.stopPropagation();
    action(event);
  });
  return node;
}

// ---- Effect: status pill (WT-037) ----
// Gives a pill a new word and fill: the word fades out, swaps and fades in while the pill eases to its new width.
export async function setPill(pill, word, fill, dur = 300) {
  const from = pill.offsetWidth;
  pill.classList.add('swap');
  await new Promise(r => setTimeout(r, dur / 2));
  pill.querySelector('span').textContent = word;
  pill.style.setProperty('--fill', fill);
  const to = pill.offsetWidth;
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) pill.animate([{ width: from + 'px' }, { width: to + 'px' }], { duration: dur, easing: 'ease-out' });
  pill.classList.remove('swap');
}
// ---- End of effect ----

// ---- Effect: progress bar (WT-104) ----
export function progress(el, value) {
  el.style.setProperty('--value', value);
  el.ariaValueNow = value;
}
// ---- End of effect ----

// A fraction of the work as the percent a bar draws, to a tenth.
export function barPercent(fraction) {
  return Math.round(Math.min(1, Math.max(0, fraction || 0)) * 1000) / 10;
}

// ---- Effect: dialog with a sticky title bar and a footer bar (WT-072) ----
// Holds `title` (the bar's <p>) on one line: back to its CSS size, then as much smaller as its line asks, `min` px
// at least, at every change of its size.
export function oneLine(title, { min = 18 } = {}) {
  const fit = () => {
    title.style.fontSize = '';
    const size = parseFloat(getComputedStyle(title).fontSize);
    if (title.scrollWidth > title.clientWidth) title.style.fontSize = `${Math.max(min, Math.floor(size * title.clientWidth / title.scrollWidth * 10) / 10)}px`;
  };
  new ResizeObserver(fit).observe(title);
  return fit;
}
// ---- End of effect ----

export function icon(name, className = 'go') {
  return `<svg class="${className}" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`;
}

// Cut on a word, never inside one.
export function cutWords(words) {
  return words.length > LONGEST_CHIP_WORDS ? `${words.slice(0, LONGEST_CHIP_WORDS - 1).split(' ').slice(0, -1).join(' ')}…` : words;
}

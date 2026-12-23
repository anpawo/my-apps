// His table, card bar, filter, copy check and ranked list templates.

import { post } from './parts.js';

// ---- Effect: table from data rows (WT-085) ----
// rows: [{column: value, tone?}]; set(rows) redraws the table.
export function table(el) {
  const make = (tag, props) => Object.assign(document.createElement(tag), props);
  return rows => {
    const cols = Object.keys(rows[0] || {}).filter(k => k !== 'tone');
    const num = cols.map(c => rows.some(r => typeof r[c] === 'number') && rows.every(r => r[c] == null || typeof r[c] === 'number'));
    const places = cols.map((c, i) => num[i] ? Math.max(0, ...rows.map(r => Math.min(2, (String(r[c] ?? '').split('.')[1] || '').length))) : 0);
    const text = (v, i) => num[i] && typeof v === 'number' ? v.toLocaleString('en-US', { minimumFractionDigits: places[i], maximumFractionDigits: places[i] }) : v ?? '';
    const tr = (tag, values, tone) => {
      const row = make('tr', { className: tone ? 't-' + tone : '' });
      row.append(...values.map((v, i) => make(tag, { className: num[i] ? 'num' : '', textContent: tag === 'th' ? v : text(v, i) })));
      return row;
    };
    el.tHead.replaceChildren(tr('th', cols));
    el.tBodies[0].replaceChildren(...rows.map(r => tr('td', cols.map(c => r[c]), r.tone)));
  };
}
// ---- End of effect ----

// ---- Effect: side bar of count cards (WT-050) ----
// bar: the panel; onChoose(card) is told each card clicked. A card's number is its data-count. On the first draw each
// number counts up from 0 (a second, half the way in its first fifth), rising out of its box from 95 % of its size.
// A click marks the card as chosen. A
// card, title or warning added to or taken from the bar fades in or out, the others move to their new place, and
// the bar's height follows, clipped to it, unless `moved()` says something else is moving them. Returns choose(card),
// to choose one from code.
export function cardBar(bar, { slide = 300, count = 1000, onChoose, moved = () => false } = {}) {
  const how = { duration: slide, easing: 'cubic-bezier(.16, 1, .3, 1)' };
  const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
  const number = card => {
    const n = card.dataset.count;
    if (n === undefined || card.querySelector('.num')) return;
    const box = document.createElement('span'), digits = document.createElement('span');
    box.className = 'num'; box.style.minWidth = `${n.length}ch`; box.append(digits); digits.textContent = n;
    card.querySelector('.name').before(box);
    // room after the name for a second digit: the bar keeps its width from 9 to 10
    card.querySelector('.name').style.paddingRight = `${Math.max(0, 2 - n.length)}ch`;
    return [digits, Number(n)];
  };
  const counting = [...bar.querySelectorAll('.card')].map(number).filter(Boolean);
  if (!still()) {
    const start = performance.now();
    requestAnimationFrame(function step(now) {
      const t = Math.min(1, Math.max(0, (now - start) / count)), k = 1 - (1 - t) ** 4;
      for (const [el, to] of counting) { el.textContent = Math.round(to * k); el.style.scale = .95 + .05 * k; el.style.translate = `0 ${.3 * (1 - k)}em`; }
      if (t < 1) requestAnimationFrame(step);
    });
  }

  // The glass, for a bar whose cards carry one (the Settings sheet's): where the outline opens, from the top of
  // its upper curve to the foot of its lower one; a click slides it from the card that had it.
  const opening = (card, glass) => {
    const top = bar.clientTop + card.offsetTop + card.clientTop + glass.offsetTop - 12;
    return [top, top + glass.offsetHeight + 24];
  };
  const open = () => {
    const card = bar.querySelector('.card[aria-current]'), glass = card?.querySelector('.card-glass');
    const [a, b] = glass ? opening(card, glass) : [0, 0];
    bar.style.setProperty('--cut-a', `${a}px`); bar.style.setProperty('--cut-b', `${b}px`);
  };
  if (bar.querySelector('.card-glass')) new ResizeObserver(open).observe(bar);
  const choose = card => {
    const was = bar.querySelector('.card[aria-current]');
    if (was === card) return;
    was?.removeAttribute('aria-current');
    card.setAttribute('aria-current', 'true');
    const glass = card.querySelector('.card-glass');
    if (!glass) return;
    open();
    const d = was ? was.getBoundingClientRect().top - card.getBoundingClientRect().top : 0;
    if (!d || still() || !bar.offsetParent) return;
    const [a, b] = opening(card, glass);
    card.style.zIndex = 1;
    glass.animate([{ transform: `translateY(${d}px)` }, { transform: 'none' }], how).finished.finally(() => { card.style.zIndex = ''; });
    bar.animate([{ '--cut-a': `${a + d}px`, '--cut-b': `${b + d}px` }, { '--cut-a': `${a}px`, '--cut-b': `${b}px` }], how);
  };
  bar.addEventListener('click', e => {
    const card = e.target.closest('.card');
    if (card && !card.disabled) { choose(card); onChoose?.(card); }
  });

  // what comes and goes: items known by their tag and their name
  const read = () => new Map([...bar.querySelectorAll('h2, .card, [role=alert]')].filter(e => !e.dataset.ghost)
    .map(e => [`${e.tagName}:${e.dataset.card ?? e.textContent}`, { el: e, top: e.offsetTop, left: e.offsetLeft, width: e.offsetWidth }]));
  let at = read(), tall = bar.offsetHeight, grow;
  new MutationObserver(changes => {
    if (!changes.some(c => [...c.addedNodes, ...c.removedNodes].some(n => n instanceof HTMLElement && !n.dataset.ghost))) return;
    for (const card of bar.querySelectorAll('.card')) number(card);
    // A hidden page (a window behind another) draws no frames, so its motions would wait and play once it shows.
    const now = read(), unseen = document.hidden || moved(), calm = still() || unseen;
    for (const [k, was] of at) {
      const e = was.el;
      if (unseen || now.has(k) || (e.isConnected && bar.contains(e))) continue;
      e.dataset.ghost = '1'; e.inert = true;
      Object.assign(e.style, { position: 'absolute', top: `${was.top}px`, left: `${was.left}px`, width: `${was.width}px`, margin: '0', pointerEvents: 'none' });
      bar.append(e);
      e.animate([{ opacity: 1 }, { opacity: 0 }], { ...how, duration: slide * 2 / 3, fill: 'forwards' }).finished.finally(() => e.remove());
    }
    for (const [k, is] of now) {
      const was = at.get(k);
      if (!was && !unseen) is.el.animate([{ opacity: 0, transform: 'scale(.97)' }, { opacity: 1, transform: 'none' }], how);
      else if (!calm && (was.top !== is.top || was.left !== is.left)) is.el.animate([{ transform: `translate(${was.left - is.left}px, ${was.top - is.top}px)` }, { transform: 'none' }], { ...how, composite: 'add' });
    }
    const from = grow?.playState === 'running' ? bar.offsetHeight : tall;
    grow?.cancel();
    Object.assign(bar.style, { overflow: '', overflowClipMargin: '' });
    at = now; tall = bar.offsetHeight;
    if (calm || from === tall) return;
    Object.assign(bar.style, { overflow: 'clip', overflowClipMargin: '1px' });
    grow = bar.animate([{ height: `${from}px` }, { height: `${tall}px` }], how);
    grow.finished.then(() => Object.assign(bar.style, { overflow: '', overflowClipMargin: '' }), () => {});
  }).observe(bar, { childList: true, subtree: true });
  return choose;
}
// ---- End of effect ----

// ---- Effect: search field and filter button with value lists (WT-030) ----
// The search lets through the rows whose text holds what is typed. A click on the button opens the lists under it,
// centred on it: a block per list, its name on a grey band over its values, each with a checkbox and the count of
// rows holding it, the most first. In a list any value ticked lets a row through, none ticked all of them; the lists
// narrow each other and the search. While values are ticked the button turns blue and says how many, the number
// sliding in from no width; the lists stay open while values are ticked, and Escape, the button or a pointerdown
// outside closes them. `at`: the button's
// wrapper, or null for the search alone; `lists`: [[name, row => its value]]; `text(row)`: what the search reads;
// `show(row, on)` shows or hides a row; `reset`, if given, clears the search and the ticks and is disabled while
// there are none.
export function tableFilter({ find, at, rows, lists = [], text, show, reset }) {
  const input = find.querySelector('input'), btn = at?.querySelector('.lists-btn'), box = at?.querySelector('.lists');
  const ticked = Object.fromEntries(lists.map(([l]) => [l, new Set()]));
  const query = () => input.value.trim().toLowerCase();
  const fits = r => (!query() || text(r).toLowerCase().includes(query())) && lists.every(([l, of]) => !ticked[l].size || ticked[l].has(of(r)));
  const open = on => { box.hidden = !on; btn.ariaExpanded = on; };
  const draw = () => box.replaceChildren(...lists.map(([l, of]) => {
    const count = new Map();
    for (const r of rows) count.set(of(r), (count.get(of(r)) ?? 0) + 1);
    const block = document.createElement('div'), name = document.createElement('p'), values = document.createElement('div');
    block.className = 'list'; block.role = 'group'; block.ariaLabel = l; name.textContent = l;
    values.append(...[...count].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([v, n]) => {
      const label = document.createElement('label'), tick = document.createElement('input'), word = document.createElement('span'), k = document.createElement('small');
      tick.type = 'checkbox'; tick.checked = ticked[l].has(v);
      tick.onchange = () => { ticked[l].has(v) ? ticked[l].delete(v) : ticked[l].add(v); refresh(false); };
      word.textContent = v; k.textContent = n;
      label.append(tick, word, k);
      return label;
    }));
    block.append(name, values);
    return block;
  }));
  // a tick leaves the lists open and drawn as they are, so a scrolled list keeps its place
const refresh = (redraw = true) => {
    const n = Object.values(ticked).reduce((n, s) => n + s.size, 0);
    if (reset) reset.disabled = !n && !query();
    for (const r of rows) show(r, fits(r));
    if (!at) return;
    btn.classList.toggle('chosen', n > 0);
    if (n) btn.querySelector('.count span').textContent = n; // closing, it keeps the last number, not a 0
    if (redraw) draw();
  };
  input.addEventListener('input', refresh);
  if (reset) reset.onclick = () => { input.value = ''; Object.values(ticked).forEach(s => s.clear()); refresh(); };
  if (at) {
    btn.onclick = () => open(box.hidden);
    addEventListener('pointerdown', e => !box.hidden && !at.contains(e.target) && open(false));
    addEventListener('keydown', e => window.vcxKeys.is(e, 'close') && !box.hidden && open(false));
  }
  refresh();
}
// ---- End of effect ----

// ---- Effect: copy to checkmark (WT-020); the page has no clipboard of its own, so the core writes it ----
// A click on button copies `text`; its copy icon turns into a check and its label into the copied one for `show` ms.
// button holds the two labels (`b`, the second hidden) and the two icons (`.go`, the second, the check, hidden).
export function copyCheck(button, text, { show = 1500 } = {}) {
  // the svgs have no hidden property, so the attribute is toggled
  const [label, done, icon, tick] = button.querySelectorAll('b, .go');
  // the old pair fades out, then the new one fades in where it was
  const fade = (els, opacity) => Promise.all(els.map(el => el.animate({ opacity }, { duration: 120, easing: 'ease-out' }).finished));
  const copied = async on => {
    await fade(on ? [label, icon] : [done, tick], [1, 0]);
    for (const el of [label, icon]) el.toggleAttribute('hidden', on);
    for (const el of [done, tick]) el.toggleAttribute('hidden', !on);
    fade(on ? [done, tick] : [label, icon], [0, 1]);
  };
  button.addEventListener('click', () => Promise.resolve(post({ type: 'copy', text: typeof text === 'function' ? text() : text })).then(() => {
    copied(true);
    setTimeout(() => copied(false), show);
  }));
}
// ---- End of effect ----

// ---- Effect: priority list reordered by drag (WT-040) ----
// A press on an item and a move of 4 px or more starts the drag; the item follows the pointer, held inside the
// list, and the place it would take is the nearest one. `change(items)` hears the new order. The window listens
// only while an item is pressed: the sheet draws a new list each time the settings change.
export function rankList(list, { slide = 200, change } = {}) {
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches, curve = 'cubic-bezier(.2, .8, .2, 1)';
  let held = null;
  const items = () => [...list.querySelectorAll('.item')];
  const move = e => {
    const h = held;
    if (!h) return;
    const dy = Math.max(-h.i * h.pitch, Math.min((h.all.length - 1 - h.i) * h.pitch, e.clientY - h.y));
    if (!h.moved && Math.abs(dy) < 4) return;
    if (!h.moved) { h.moved = true; h.item.classList.add('held'); }
    h.dy = dy; h.to = Math.round(h.i + dy / h.pitch);
    h.item.style.transform = `translateY(${dy}px)`;
    h.all.forEach((el, j) => {
      if (el === h.item) return;
      const shift = h.i < j && j <= h.to ? -h.pitch : h.to <= j && j < h.i ? h.pitch : 0;
      el.style.transition = still ? 'none' : `transform ${slide}ms ${curve}, background-color 150ms`;
      el.style.transform = shift ? `translateY(${shift}px)` : '';
    });
  };
  const drop = () => {
    const h = held;
    held = null;
    removeEventListener('pointermove', move);
    removeEventListener('pointerup', drop);
    removeEventListener('pointercancel', drop);
    if (!h?.moved) return;
    h.item.classList.remove('held');
    for (const el of h.all) { el.style.transition = 'none'; el.style.transform = ''; }
    const places = [...list.querySelectorAll('.place')], order = h.all.filter(el => el !== h.item);
    order.splice(h.to, 0, h.item);
    order.forEach((el, j) => places[j].append(el));
    void list.offsetHeight;
    for (const el of h.all) el.style.transition = '';
    // the item let go glides from where the pointer left it into its place
    const off = h.dy - (h.to - h.i) * h.pitch;
    if (off && !still) h.item.animate([{ transform: `translateY(${off}px)` }, { transform: 'none' }], { duration: slide, easing: curve });
    if (h.to !== h.i) change?.(order);
  };
  list.addEventListener('pointerdown', e => {
    const item = e.target.closest('.item');
    if (!item || e.button) return;
    const all = items(), i = all.indexOf(item);
    held = { item, all, i, y: e.clientY, to: i, dy: 0, moved: false, pitch: all.length > 1 ? all[1].getBoundingClientRect().top - all[0].getBoundingClientRect().top : 0 };
    addEventListener('pointermove', move);
    addEventListener('pointerup', drop);
    addEventListener('pointercancel', drop);
  });
}
// ---- End of effect ----

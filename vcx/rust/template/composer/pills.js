// The pills of the strip packed in rows, each gliding to its place.

import { strip } from './layout.js';

// The address pills' glide, template 32.
const PILL_GLIDE_MS = 300;

// ---- Effect: address pills pack onto the fewest lines. Copy from here ----
// The order that lays items `w` px wide, `gap` apart, on the fewest lines `line` px wide: the widest first, each on
// the first line with room for it (first-fit decreasing), a line's items in their own order; `last` px kept at the
// end of the last line.
function pack(w, line, gap, last = 0) {
  const lines = [], all = w.map((x, n) => [x, n]);
  if (last) all.push([last, -1]);
  for (const [x, n] of all.sort((a, b) => b[0] - a[0])) {
    let at = lines.find(l => l.room >= x);
    if (!at) lines.push(at = { room: line, of: [] });
    at.room -= x + gap;
    at.of.push(n);
  }
  const ends = l => (l.of.includes(-1) ? 1 : 0);
  return lines.sort((a, b) => ends(a) - ends(b)).flatMap(l => l.of.filter(n => n >= 0).sort((a, b) => a - b));
}

// Lays the pills of `dd` in that order (their CSS order) whenever it changes size or holds other pills; a pill that
// moves glides from where it stood in `dur` ms, a new one grows in, and the field eases to its new height.
function packPills(dd, { dur = 300 } = {}) {
  const was = new Map(), calm = matchMedia('(prefers-reduced-motion: reduce)').matches;
  let tall = 0;
  // its place in the layout, whatever glide is under way
  const at = el => [el.offsetLeft, el.offsetTop];
  const lay = () => {
    const pills = [...dd.children];
    if (pills.length === 0) return void (tall = 0);
    pack(pills.map(p => p.offsetWidth + 1), dd.clientWidth, parseFloat(getComputedStyle(dd).columnGap) || 0)
      .forEach((n, k) => { pills[n].style.order = k; });
    for (const k of pills) {
      const [x, y] = at(k), old = was.get(k);
      if (!old) k.animate({ opacity: [0, 1], scale: [0.85, 1] }, { duration: calm ? 100 : dur * 0.7, easing: 'ease-out' });
      else if (!calm && (old[0] !== x || old[1] !== y)) k.animate({ translate: [`${old[0] - x}px ${old[1] - y}px`, '0 0'] }, { duration: dur, easing: 'cubic-bezier(.2,.8,.2,1)' });
      was.set(k, [x, y]);
    }
    // the height its pills take, whatever the height animation shows meanwhile
    const h = Math.max(...pills.map(k => k.offsetTop + k.offsetHeight)) - Math.min(...pills.map(k => k.offsetTop));
    if (tall && h !== tall && !calm) {
      const from = dd.getAnimations().length ? dd.offsetHeight : tall;
      dd.getAnimations().forEach(a => a.cancel());
      dd.animate({ height: [from + 'px', h + 'px'], overflow: ['clip', 'clip'] }, { duration: dur, easing: 'cubic-bezier(.2,.8,.2,1)' });
    }
    tall = h;
  };
  new ResizeObserver(lay).observe(dd);
  new MutationObserver(lay).observe(dd, { childList: true });
}
// ---- End of effect ----

packPills(strip, { dur: PILL_GLIDE_MS });

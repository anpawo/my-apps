// Paints ranges of the page with a CSS highlight, replacing those it painted before under the same name.

const supported = typeof Highlight === 'function' && window.CSS && CSS.highlights;
const highlights = new Map();

// WebKit up to 26.6 erases nothing when CSS.highlights.set or delete drops a highlight: the old ranges stay coloured on
// screen. Only the highlight's own clear and add repaint, so each name keeps one highlight for good.
export function highlight(name, ranges) {
  if (!supported) return;
  if (!highlights.has(name)) highlights.set(name, new Highlight());
  const painted = highlights.get(name);
  painted.clear();
  for (const range of ranges) painted.add(range);
  if (!ranges.length) CSS.highlights.delete(name);
  else if (!CSS.highlights.has(name)) CSS.highlights.set(name, painted);
}

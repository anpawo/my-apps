// What the parts of the transcript share: its rows, its sections and where he is reading.

// The folds: the work block opens and shuts in 0.28 s, an action in 0.25 s; left while scrolled inside, the
// transcript rises to the block's header in 0.3 s before it shuts.
export const WORK_GLIDE_MS = 280;
export const GLIDE_EASING = 'cubic-bezier(0.4, 0, 0.2, 1)';
export const rows = new Map();
export const unfolded = new Set();

// A question taller than this many lines shows only its first until a click opens it.
export const FOLDED_QUESTION_LINES = 3.5;
// The question he sent last folds only past this many: he has just written it and reads its answer under it.
export const FRESH_QUESTION_LINES = 10;
export const SECONDS_PER_MINUTE = 60;
export const data = new Map();
// The row each node was drawn from: a node is drawn again only when its row changed.
export const drawnFrom = new Map();
export const sectionNodes = new Map();
export const workRows = new WeakMap();
export const turnRows = new Set();
export const live = new Set();

// What more than one of these files writes.
export const shared = {
  // `sent`: a message just left the composer and its row is not drawn yet; `atEnd`: the reader is at the transcript's end.
  sent: false,
  // Whether the transcript follows its end: true until the reader scrolls away from it, whatever the page measures in
  // a window that is hidden or covered and draws no frames, where nothing re-pins between two patches.
  atEnd: true,
  readerAt: -Infinity,
  meta: {},
  ids: [],
  // Rows drawn while a message is applied fade in; rows drawn again as the reader scrolls back do not.
  entering: false,
  // While a message is applied with the view held at the end, the window is the transcript's end.
  pinning: false,
};

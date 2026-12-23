// A project of the Sessions block, or the part of it one column holds.

import { make } from '../dom.js';

// `cards` under the project's `name`, each sub-project's name above its first one.
export function groupNode({ name, cards }) {
  const node = make('section', 'bar-group');
  if (name) node.append(make('h2', 'bar-head', name));
  cards.forEach(({ node: card, sub }, at) => {
    if (sub && sub !== cards[at - 1]?.sub) node.append(make('div', 'bar-sub', sub));
    node.append(card);
  });
  return node;
}

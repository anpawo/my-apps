// The linked sessions on the right of the status line: each one's name, its last lines while the pointer is on it,
// its whole chat in a popup on a click.

import { $, make } from '../dom.js';
import { state } from './state.js';
import { drawChat, openChat } from './linked-chat.js';

const PEEK_GAP_PX = 6;
export const STATE_WORDS = { working: 'Working', pending: 'Pending action', waiting: 'Waiting on you', failed: 'Failed', fresh: 'Starting', ready: 'Ready' };
const nodes = new Map();
let peeked = null;

export function linkedPeek() {
  const peek = make('div', 'peek-bubble');
  peek.id = 'linked-peek';
  peek.ariaHidden = 'true';
  return peek;
}

function lineOf({ kind, text }) {
  return make('p', `peek-${kind}`, String(text).split('\n')[0]);
}

function drawPeek() {
  const peek = $('linked-peek'), session = (state.linkedSessions || []).find(each => each.id === peeked), chip = nodes.get(peeked);
  peek.classList.toggle('on', Boolean(session && chip));
  if (!session || !chip) return;
  const head = make('p', 'peek-head');
  head.append(make('b', '', session.name), make('span', '', STATE_WORDS[session.state] || session.state));
  const lines = session.lines.length ? session.lines.map(lineOf) : [make('p', 'peek-none', 'Nothing yet')];
  peek.replaceChildren(head, ...lines);
  const at = chip.getBoundingClientRect();
  peek.style.right = `${innerWidth - at.right}px`;
  peek.style.bottom = `${innerHeight - at.top + PEEK_GAP_PX}px`;
}

function chipFor(session) {
  let chip = nodes.get(session.id);
  if (!chip) {
    chip = make('span', 'linked-chip react');
    chip.role = 'button';
    chip.append(make('i'), make('span'));
    chip.addEventListener('pointerenter', () => { peeked = session.id; drawPeek(); });
    chip.addEventListener('pointerleave', () => { peeked = null; drawPeek(); });
    chip.addEventListener('click', () => { peeked = null; drawPeek(); openChat(session.id); });
    nodes.set(session.id, chip);
  }
  chip.dataset.state = session.state;
  chip.lastChild.textContent = session.name;
  return chip;
}

export function drawLinked() {
  const sessions = state.linkedSessions || [];
  const chips = sessions.map(chipFor);
  for (const [id, chip] of nodes) if (!sessions.some(session => session.id === id)) { chip.remove(); nodes.delete(id); }
  const row = $('status-linked');
  if (chips.some((chip, at) => row.children[at] !== chip) || row.children.length !== chips.length) row.replaceChildren(...chips);
  drawPeek();
  drawChat();
}

export function linkedDump() {
  return { names: [...$('status-linked').children].map(chip => chip.textContent), peek: $('linked-peek').classList.contains('on') ? $('linked-peek').innerText : null };
}

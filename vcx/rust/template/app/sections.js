// The turns of the transcript: what each one holds.

import { make } from '../dom.js';
import { reducedMotion } from './page.js';
import { nodeOf } from './rows.js';
import { countsLine, workBlock } from './work.js';
import { sectionList } from './window.js';
import { data, rows, sectionNodes, shared, turnRows, WORK_GLIDE_MS } from './state.js';

function heads(row) {
  return row.kind === 'user' || (row.kind === 'peer' && row.items[0] && row.items[0].direction === 'received');
}

// A question, or a message from another session, opens a section.
export function sections() {
  const found = [];
  let current = null;
  for (const id of shared.ids) {
    const row = data.get(id);
    if (!row) continue;
    if (!current || heads(row)) {
      current = { id, question: heads(row) ? row : null, rows: [] };
      found.push(current);
      if (current.question) continue;
    }
    current.rows.push(row);
  }
  return found;
}

// The last assistant message answers, earlier ones are notes, tool activity folds into one block.
export function parts(sectionRows) {
  const part = {
    trail: [], debates: [], notes: [], last: null, sent: [], notices: [], answered: [], replied: new Set()
  };
  for (const row of sectionRows) {
    switch (row.kind) {
      case 'assistant':
        if (row.items.length && row.items.every(item => item.sessionTasks && !item.html)) continue;
        if (part.last) part.notes.push(part.last);
        part.last = row;
        continue;
      case 'linked': continue;
      case 'peer': part.sent.push(row); continue;
      case 'notice': part.notices.push(row); continue;
      case 'answered':
        part.answered.push(row);
        if (part.last) part.replied.add(part.last);
        continue;
      case 'debate': part.debates.push(row); break;
      default: part.trail.push(row);
    }
  }
  return part;
}

export function ended(row) {
  return row.items.some(item => item.endedTurn);
}

export function sectionNode(id) {
  let node = sectionNodes.get(id);
  if (!node) {
    node = make('section', 'turn');
    node.dataset.section = id;
    sectionNodes.set(id, node);
  }
  return node;
}

// Moves only the nodes out of place: a patch that adds one row moves one node, not the thread.
export function place(parent, children) {
  let cursor = parent.firstElementChild;
  let wanted;
  for (const child of children) {
    if (cursor && child !== cursor) {
      wanted ??= new Set(children);
      while (cursor && !wanted.has(cursor)) {
        const obsolete = cursor;
        cursor = cursor.nextElementSibling;
        obsolete.remove();
      }
    }
    if (child === cursor) cursor = cursor.nextElementSibling;
    else parent.insertBefore(child, cursor);
  }
  while (cursor) {
    const next = cursor.nextElementSibling;
    cursor.remove();
    cursor = next;
  }
}

// A message can become a thought when the next tool starts. Only a confirmed answer can stream in the chat.
// Of the answers to one question, only the newest is shown, with those he replied to through a question card
// (03/12: "I must no longer see the old answers between my last question and the current result").
export function spokenRows(part) {
  const said = (part.last ? [...part.notes, part.last] : part.notes)
    .filter(row => ended(row) || (row === part.last && !row.items.some(item => item.thought) &&
      (!turnRows.has(row) || row.items.some(item => item.finalAnswer))));
  return said.filter((row, at) => at === said.length - 1 || part.replied.has(row));
}

// An answer on the page that a newer one replaces shrinks away instead of vanishing. A hidden window draws no
// frames and would never end the motion, so there it goes at once.
const leaving = new WeakSet();

function leavingNode(row) {
  const node = rows.get(row.id);
  if (!node?.isConnected || document.hidden) return null;
  if (!leaving.has(node)) {
    leaving.add(node);
    const from = { height: `${node.offsetHeight}px`, opacity: 1 };
    const to = reducedMotion.matches ? { ...from, opacity: 0 } : { height: '0px', marginTop: '0px', marginBottom: '0px', paddingTop: '0px', paddingBottom: '0px', opacity: 0 };
    node.style.overflow = 'hidden';
    node.animate([from, to], { duration: WORK_GLIDE_MS, easing: 'ease-out', fill: 'forwards' }).finished.then(() => node.remove(), () => node.remove());
  }
  return node;
}

export const busyAt = at => Boolean(shared.meta.busy) && at === sectionList.length - 1;

export function sectionChildren(section, working, kept) {
  const part = parts(section.rows);
  const children = [];
  if (section.question) {
    const question = nodeOf(section.question);
    question.classList.toggle('heading', true);
    children.push(question);
  }
  const answers = part.debates.map(nodeOf);
  const spoken = spokenRows(part);
  const spokenNodes = spoken.map(nodeOf);
  spoken.forEach((row, at) => {
    const node = spokenNodes[at];
    const final = row === part.last;
    node.classList.toggle('lead', at === 0);
    node.classList.toggle('final', final);
    node.classList.toggle('settled', final && !working);
  });
  // His answers to the agent's questions stand between the answers, where he gave them.
  for (const row of section.rows) {
    if (row.kind === 'answered') answers.push(nodeOf(row));
    else if (row.kind === 'linked' && row.items.some(item => item.html)) answers.push(nodeOf(row));
    else if (spoken.includes(row)) answers.push(spokenNodes[spoken.indexOf(row)]);
    else if (row.kind === 'assistant' && ended(row) && spoken.length) {
      const node = leavingNode(row);
      if (node) answers.push(node);
    }
  }
  // An older answer still shrinking away does not part the name from the answer that replaces it.
  const named = spoken.length > 0 && answers.find(node => !leaving.has(node)) === spokenNodes[0];
  if (spoken.length) spokenNodes[0].classList.toggle('named', named);
  const counts = countsLine(section, part, working, kept, named ? spoken[0] : null);
  if (counts) children.push(counts);
  children.push(...answers);
  if (part.sent.length) {
    kept.add(`sent:${section.id}`);
    children.push(workBlock(`sent:${section.id}`, part.sent, 'sent'));
  }
  children.push(...part.notices.map(nodeOf));
  return children;
}

// The turns of the transcript: what each one holds.

import { make } from '../dom.js';
import { reducedMotion } from './page.js';
import { nodeOf } from './rows.js';
import { countsLine } from './counts.js';
import { workBlock } from './work.js';
import { sectionList } from './window.js';
import { data, rows, sectionNodes, shared, WORK_GLIDE_MS } from './state.js';

function heads(row) {
  return row.kind === 'user' || (row.kind === 'peer' && row.items[0] && row.items[0].direction === 'received');
}

// A question, or a message from another session, opens a section. One he sent while a turn ran is `steered`: the
// agent got it mid-turn and answers it before going on with the work.
export function sections() {
  const found = [];
  let current = null;
  let running = false;
  for (const id of shared.ids) {
    const row = data.get(id);
    if (!row) continue;
    if (!current || heads(row)) {
      current = { id, question: heads(row) ? row : null, rows: [], steered: heads(row) && row.kind === 'user' && running };
      found.push(current);
      if (current.question) continue;
    }
    current.rows.push(row);
    if (ended(row)) running = false;
    else if (row.kind === 'assistant' || row.kind === 'activity') running = true;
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

// Every message of the turn on screen is in the chat: its thoughts, the messages followed by more tools, stand above its
// answer, while its commands stay in the status line and the actions fold (17/12: "dissociate both so u release in the
// chat the thoughts"). Of the answers to one question, only the newest is shown, with those he replied to through a
// question card (03/12: "I must no longer see the old answers between my last question and the current result").
// A question sent mid-turn keeps the agent's first message after it as its answer, even as the work goes on
// (16/12: "when asking a question in between a long thought, it can answer the small question while keeping up the work").
export function spokenRows(part, section) {
  const said = part.last ? [...part.notes, part.last] : part.notes;
  const answers = said.filter(ended);
  const newest = answers.at(-1);
  // The turn on screen starts after the answer before it: the one before a finished turn's own, or the one a running turn follows.
  const before = said.at(-1) === newest ? answers.at(-2) : newest;
  const from = before ? said.indexOf(before) + 1 : 0;
  const shown = said.filter((row, at) => at >= from || row === newest || part.replied.has(row));
  const reply = steeredReply(part, section);
  return reply && !shown.includes(reply) ? [reply, ...shown] : shown;
}

export function steeredReply(part, section) {
  if (!section?.steered) return null;
  return (part.last ? [...part.notes, part.last] : part.notes).find(row => row.items.some(item => item.html)) || null;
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

const isAnswer = row => ended(row) || row.items.some(item => item.finalAnswer);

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
  const spoken = spokenRows(part, section);
  const spokenNodes = spoken.map(nodeOf);
  const reply = steeredReply(part, section);
  // The message being written while the turn runs is its current thought until it turns out to be the answer.
  const thinking = spoken.filter(row => row !== reply && (row.items.some(item => item.thought) ||
    (working && row === part.last && !isAnswer(row))));
  const lastThought = spoken.indexOf(thinking.at(-1));
  const collapsed = !working || spoken.some((row, at) => at > lastThought && isAnswer(row));
  const lead = spoken.find(row => !thinking.includes(row));
  spoken.forEach((row, at) => {
    const node = spokenNodes[at];
    const final = row === part.last;
    node.classList.toggle('thought', thinking.includes(row));
    node.classList.toggle('lead', row === lead);
    node.classList.toggle('final', final);
    node.classList.toggle('settled', final && !working);
  });
  // His answers to the agent's questions stand between the answers, where he gave them.
  for (const row of section.rows) {
    if (row.kind === 'answered') answers.push(nodeOf(row));
    else if (row.kind === 'linked' && row.items.some(item => item.html)) answers.push(nodeOf(row));
    else if (spoken.includes(row) && !thinking.includes(row)) answers.push(spokenNodes[spoken.indexOf(row)]);
    else if (row.kind === 'assistant' && ended(row) && spoken.length) {
      const node = leavingNode(row);
      if (node) answers.push(node);
    }
  }
  const counts = countsLine(section, part, working, kept, thinking.map(row => spokenNodes[spoken.indexOf(row)]), collapsed);
  if (counts) children.push(counts);
  children.push(...answers);
  if (part.sent.length) {
    kept.add(`sent:${section.id}`);
    children.push(workBlock(`sent:${section.id}`, part.sent, 'sent'));
  }
  children.push(...part.notices.map(nodeOf));
  return children;
}

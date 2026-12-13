// One row of the transcript, drawn by its kind.

import { make } from '../dom.js';
import { post } from './page.js';
import { canKeepShortQuestion, userItem } from './prompts.js';
import { answerItem, linkSessions } from './answers.js';
import { actionContent } from './actions.js';
import { place } from './sections.js';
import { drawnFrom, rows, shared } from './state.js';

export let drawing = null;

function turnBubble(turn, body) {
  const bubble = make('div', 'turn-bubble');
  const color = window.vcxModels.COLORS[turn.speaker];
  bubble.dataset.speaker = turn.speaker;
  if (color) bubble.style.setProperty('--speaker', color);
  bubble.append(make('span', 'speaker', window.vcxModels.speaker(turn, shared.meta)), body);
  return bubble;
}

function debateItem(item) {
  const debate = make('div', 'debate');
  const turns = item.turns || [];
  for (const turn of turns) {
    const prose = make('div', 'prose');
    prose.innerHTML = turn.html;
    linkSessions(prose);
    debate.append(turnBubble(turn, prose));
  }
  if (!turns.length) {
    const asked = window.vcxModels.asked(item.command || item.title || '');
    const text = item.status === 'inProgress' ? `Asking ${asked}…` : item.failed ? `The round failed: ${item.title}` : item.title;
    const waiting = make('p', 'waiting');
    if (item.status === 'inProgress') waiting.append(make('span', 'spinner'));
    waiting.append(text);
    debate.append(turnBubble({ speaker: window.vcxProviders.host().name }, waiting));
  }
  return debate;
}

function noticeItem(item) {
  const notice = make('div', 'notice-line');
  notice.append(make('p', 'notice-text', item.text));
  if (item.link) {
    const link = make('a', 'notice-link', item.link.label);
    link.href = item.link.path;
    notice.append(link);
  }
  return notice;
}

// A question he answered in the question panel, kept in the chat: what was asked, then what he chose.
function answeredItem(item) {
  const card = make('div', item.dismissed ? 'asked dismissed' : 'asked');
  const head = make('p', 'question-head');
  const title = item.dismissed ? 'Question dismissed' : item.questions.length > 1 ? 'Your answers' : 'Your answer';
  const header = item.questions.length === 1 && item.questions[0].header;
  head.append(make('span', 'question-icon'), make('span', 'question-title', [title, header].filter(Boolean).join(' · ')));
  card.append(head);
  for (const asked of item.questions) {
    const entry = make('div', 'asked-question');
    entry.append(make('p', 'question-text', asked.question));
    if (asked.answers.length) entry.append(...asked.answers.map(answer => make('p', 'asked-answer', answer)));
    else if (!item.dismissed) entry.append(make('p', 'asked-none', 'No answer'));
    card.append(entry);
  }
  return card;
}

function peerItem(item) {
  const first = (item.text || '').split('\n')[0];
  const peer = make('p', item.failed ? 'peer-line failed' : 'peer-line', item.title + (first ? ` · ${first}` : ''));
  peer.dataset.direction = item.direction || 'received';
  // A click asks Fleet to bring up the window or tab of the session on the other end.
  peer.role = 'button';
  peer.classList.add('react');
  peer.addEventListener('click', () => item.peer && post({ type: 'focusPeer', pid: item.peer.pid, startedAt: item.peer.startedAt }));
  return peer;
}

function content(row, previous) {
  const items = row.items;
  switch (row.kind) {
    case 'user': return items.map(userItem);
    case 'assistant':
    case 'linked': return items.filter(item => item.type === 'agentMessage').map(answerItem);
    case 'debate': return items.slice(0, 1).map(debateItem);
    case 'notice': return items.map(noticeItem);
    case 'answered': return items.map(answeredItem);
    case 'peer': return items.map(peerItem);
    default: return actionContent(items, shared.detailsOn ? undefined : previous?.items);
  }
}

export function nodeOf(row) {
  const node = rows.get(row.id);
  return node && drawnFrom.get(row.id) === row ? node : draw(row);
}

function draw(row) {
  let node = rows.get(row.id);
  const previous = node ? drawnFrom.get(row.id) : undefined;
  drawnFrom.set(row.id, row);
  if (!node) {
    node = make('div', shared.entering ? 'row enter' : 'row');
    node.dataset.row = row.id;
    rows.set(row.id, node);
  }
  const sameKind = previous?.kind === row.kind;
  if (sameKind && row.kind === 'user' && canKeepShortQuestion(node, row)) return node;
  if (!sameKind) node.dataset.kind = row.kind;
  drawing = node;
  const children = content(row, sameKind ? previous : undefined);
  if (children !== null) place(node, children);
  drawing = null;
  return node;
}

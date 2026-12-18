// A linked session's chat in a popup over the host's (17/12: "it should open a popup with the chats of that session"):
// the core streams that session's own `full` and `patch` views while it is open, drawn with the transcript's rows.

import { $, make } from '../dom.js';
import { userItem } from '../app/prompts.js';
import { answerItem } from '../app/answers.js';
import { actionContent } from '../app/actions.js';
import { post } from './parts.js';
import { state } from './state.js';
import { STATE_WORDS } from './linked.js';

// A long session shows its last rows: the popup is a look at what it does now, not its whole history.
const SHOWN_ROWS = 80;
const OPEN_MS = 240;
const FIELD_MAX_PX = 160;
const chat = { session: null, rows: new Map(), order: [], drawn: new Map() };

export function chatPopup() {
  const popup = make('div');
  popup.id = 'linked-chat';
  popup.hidden = true;
  popup.role = 'dialog';
  const veil = make('div', 'veil');
  veil.addEventListener('click', () => closeChat());
  const glass = make('div', 'glass');
  const head = make('header');
  const close = make('button', 'close', '×');
  close.type = 'button';
  close.ariaLabel = 'Close';
  close.addEventListener('click', () => closeChat());
  head.append(make('i'), make('b'), make('span', 'state'), close);
  glass.append(head, make('div', 'chat-rows'), composer());
  popup.append(veil, glass);
  addEventListener('keydown', event => {
    if (popup.hidden || event.defaultPrevented) return;
    if (window.vcxKeys.is(event, 'close')) {
      event.preventDefault();
      closeChat();
    } else if (!popup.contains(event.target) && !event.metaKey && !event.ctrlKey && event.key.length === 1) {
      // While it is open, typing goes to its field, not the window's own composer.
      popup.querySelector('textarea').focus();
      event.stopPropagation();
    }
  }, true);
  return popup;
}

// What he types here goes to the linked session as if typed in its own window.
function composer() {
  const form = make('form', 'chat-composer');
  const field = make('textarea');
  field.rows = 1;
  field.placeholder = 'Write to this session…';
  field.ariaLabel = 'Message to the linked session';
  const send = make('button', 'chat-send');
  send.type = 'submit';
  send.ariaLabel = 'Send';
  const fit = () => {
    field.style.height = 'auto';
    field.style.height = `${Math.min(field.scrollHeight, FIELD_MAX_PX)}px`;
  };
  field.addEventListener('input', fit);
  field.addEventListener('keydown', event => {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      form.requestSubmit();
    }
  });
  form.addEventListener('submit', event => {
    event.preventDefault();
    const text = field.value.trim();
    if (!text || !chat.session) return;
    post({ type: 'linkedSend', session: chat.session, text });
    field.value = '';
    fit();
    const box = $('linked-chat').querySelector('.chat-rows');
    box.scrollTop = box.scrollHeight;
  });
  form.append(field, send);
  return form;
}

export const chatSession = () => chat.session;

export function openChat(session) {
  if (chat.session === session) return;
  if (chat.session) post({ type: 'linkedChat', session: chat.session, open: false });
  Object.assign(chat, { session, rows: new Map(), order: [], drawn: new Map() });
  const popup = $('linked-chat');
  popup.querySelector('.chat-rows').replaceChildren(make('p', 'chat-none', 'Loading its chat…'));
  popup.hidden = false;
  popup.classList.remove('closing');
  popup.animate({ opacity: [0, 1] }, { duration: OPEN_MS, easing: 'ease-out' });
  popup.querySelector('.glass').animate({ scale: [0.97, 1] }, { duration: OPEN_MS, easing: 'ease-out' });
  drawHead();
  popup.querySelector('textarea').focus();
  post({ type: 'linkedChat', session, open: true });
}

export function closeChat() {
  const popup = $('linked-chat');
  if (!chat.session) return;
  post({ type: 'linkedChat', session: chat.session, open: false });
  chat.session = null;
  popup.classList.add('closing');
  popup.animate({ opacity: [1, 0] }, { duration: OPEN_MS, easing: 'ease-out' }).onfinish = () => {
    if (!chat.session) popup.hidden = true;
  };
}

function drawHead() {
  const session = (state.linkedSessions || []).find(each => each.id === chat.session);
  const head = $('linked-chat').querySelector('header');
  if (!session) return closeChat();
  head.dataset.state = session.state;
  head.querySelector('b').textContent = session.name;
  head.querySelector('.state').textContent = STATE_WORDS[session.state] || session.state;
}

function rowNodes(row) {
  switch (row.kind) {
    case 'user': return row.items.map(userItem);
    case 'assistant':
    case 'linked': return row.items.filter(item => item.type === 'agentMessage').map(answerItem);
    case 'activity': return actionContent(row.items);
    default: return [];
  }
}

function drawRow(row) {
  const kept = chat.drawn.get(row.id);
  if (kept?.row === row) return kept.node;
  const node = make('div', `chat-row ${row.kind}`);
  node.append(...rowNodes(row));
  chat.drawn.set(row.id, { row, node });
  return node;
}

function drawRows() {
  const box = $('linked-chat').querySelector('.chat-rows');
  const atEnd = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
  const shown = chat.order.slice(-SHOWN_ROWS).map(id => chat.rows.get(id)).filter(Boolean);
  const nodes = shown.map(drawRow).filter(node => node.childElementCount);
  box.replaceChildren(...(nodes.length ? nodes : [make('p', 'chat-none', 'Nothing yet')]));
  for (const id of chat.drawn.keys()) if (!chat.rows.has(id)) chat.drawn.delete(id);
  if (atEnd) box.scrollTop = box.scrollHeight;
}

// The session's own page messages, applied as the transcript applies them.
export function takeChat(message) {
  if (message.session !== chat.session) return;
  const view = message.view;
  if (view.type === 'full') {
    chat.rows = new Map(view.rows.map(row => [row.id, row]));
    chat.order = view.rows.map(row => row.id);
  } else {
    for (const row of view.rows || []) {
      if (!chat.rows.has(row.id) && !view.order) chat.order.push(row.id);
      chat.rows.set(row.id, row);
    }
    if (view.order) {
      chat.order = view.order.filter(id => chat.rows.has(id));
      for (const id of [...chat.rows.keys()]) if (!view.order.includes(id)) chat.rows.delete(id);
    }
  }
  drawRows();
}

export function drawChat() {
  if (chat.session) drawHead();
}

export function chatDump() {
  const popup = $('linked-chat');
  return popup.hidden || !chat.session ? null : { session: chat.session, title: popup.querySelector('header b').textContent, rows: [...popup.querySelectorAll('.chat-row')].map(node => node.innerText.trim()) };
}

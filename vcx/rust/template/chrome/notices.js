// The notices over the composer.

import { $, make } from '../dom.js';
import { button, icon, post } from './parts.js';

const NOTICE_SPRING = { duration: 350, easing: 'cubic-bezier(.2, .9, .25, 1)' };
// A reconnect shows its card only once it has lasted this long: a build swap reconnects within it, and its card
// flashed in the middle of the window on every swap (18/12).
const RECONNECT_GRACE_MS = 4000;
let reconnecting = null;

function noticeCard(kind, text, message) {
  const card = make('li', kind);
  const symbol = make('span', 'symbol');
  symbol.innerHTML = icon(kind === 'connection' ? 'link' : 'warning');
  const body = make('div', 'message');
  body.append(make('strong', '', text));
  if (message.detail && kind !== 'connection') body.append(make('p', '', message.detail));
  if (message.folder) body.append(make('code', '', message.folder));
  if (message.errors?.length) {
    const errors = make('ul');
    for (const error of message.errors) errors.append(make('li', '', error));
    body.append(errors);
  }
  if (message.retryTemplate) {
    const retry = button('b b-default sm', '', () => {
      retry.disabled = true;
      retry.textContent = 'Retrying…';
      window.composer.flushDraft();
      post({ type: 'retryTemplate' });
    });
    retry.innerHTML = icon('retry') + 'Retry template';
    body.append(retry);
  }
  const dismiss = button('b b-ghost icon sm', '', () => {
    card.remove();
    $('notice').hidden = !$('notice').childElementCount;
  });
  dismiss.ariaLabel = 'Dismiss ' + text;
  dismiss.innerHTML = icon('close');
  card.append(symbol, body, dismiss);
  return card;
}

export function showNotice(message) {
  const link = message.type === 'link';
  if (link) {
    clearTimeout(reconnecting);
    reconnecting = null;
    if (message.state === 'reconnecting' && !$('notice').querySelector('.connection')) {
      reconnecting = setTimeout(() => {
        reconnecting = null;
        drawNotice(message, true);
      }, RECONNECT_GRACE_MS);
      return;
    }
  }
  drawNotice(message, link);
}

function drawNotice(message, link) {
  const list = $('notice');
  const kind = link ? 'connection' : message.retryTemplate ? 'template' : 'problem';
  const text = link ? (message.state === 'connected' ? '' : message.detail) : message.text;
  const before = new Map([...list.children].map(c => [c, c.getBoundingClientRect().top]));
  for (const c of before.keys()) {
    if (c.classList.contains(kind) && (kind !== 'problem' || c.querySelector('strong').textContent === text)) c.remove();
  }
  if (!text) {
    if (!link) list.querySelectorAll('.problem').forEach(c => c.remove());
    list.hidden = !list.childElementCount;
    return;
  }
  const card = noticeCard(kind, text, message);
  list.hidden = false;
  list.prepend(card);
  list.scrollTop = 0;
  if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
  card.animate({ scale: [0.95, 1], opacity: [0, 1] }, NOTICE_SPRING);
  for (const [c, top] of before) if (c.isConnected) c.animate({ translate: [`0 ${top - c.getBoundingClientRect().top}px`, '0 0'] }, NOTICE_SPRING);
}

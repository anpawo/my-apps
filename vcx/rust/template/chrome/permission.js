// The agent's permission prompt.

import { $, make } from '../dom.js';
import { button, oneLine, post } from './parts.js';
import { shared, shown, state } from './state.js';

const DIALOG_POP_MS = 100;
const TITLE_MIN_PX = 12;

function answer(request, decision) {
  shared.answering = request.id;
  post({ type: 'answer', session: request.session, requestId: request.session ? request.id : undefined, rpcID: request.rpcID, method: request.method, result: { decision } });
  drawPermission();
}

// In the bar dialog, the first pending approval; a question is drawn by the transcript's
// question card.
export function drawPermission() {
  const request = (state.meta.requests || [])[0] || state.linkedRequests?.find(card => card.kind === 'approval');
  const card = $('permission');
  card.hidden = !request || request.kind !== 'approval';
  if (card.hidden) {
    shown.request = '';
    return card.replaceChildren();
  }
  const sent = shared.answering === request.id;
  const head = make('div', 'bar'), name = make('div'), title = make('p', '', request.agent ? `${request.agent} · Permission requested` : 'Permission requested');
  name.append(title);
  head.append(name);
  const body = make('div', 'body');
  body.append(make('p', 'reason', request.reason), make('pre', 'detail', request.detail));
  const foot = make('div', 'foot');
  foot.append(...[['cancel', 'Cancel', 'ub outline first'], ['decline', 'Decline', 'ub outline'], ['accept', 'Allow', 'ub primary']].map(([decision, label, className]) => {
    const choice = button(className, label, () => answer(request, decision));
    choice.dataset.decision = decision;
    choice.disabled = sent || (decision === 'accept' && request.canAllow === false);
    return choice;
  }));
  card.dataset.request = request.id;
  card.replaceChildren(head, body, foot);
  oneLine(title, { min: TITLE_MIN_PX });
  if (shown.request === request.id) return;
  shown.request = request.id;
  if (!matchMedia('(prefers-reduced-motion: reduce)').matches) card.animate({ opacity: [0, 1], scale: [0.95, 1] }, { duration: DIALOG_POP_MS, easing: 'ease-out' });
}

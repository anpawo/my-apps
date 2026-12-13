// The sign-in panel.

import { $, make } from '../dom.js';
import { button } from './parts.js';
import { command } from './popovers.js';
import { state } from './state.js';

// The sign-in panel, above the composer as the permission prompt is: the bar dialog (WT-072) with one button.
export function loginPanel() {
  const node = make('section', 'dialog light');
  node.id = 'login';
  node.hidden = true;
  const bar = make('header', 'bar');
  const title = make('div');
  title.append(make('p'));
  const body = make('pre', 'body');
  const foot = make('div', 'foot');
  foot.append(button('ub outline', '', () => {
    // `/login cancel` stops the sign-in under way, `/login dismiss` clears the message.
    command(state.login && state.login.signingIn ? '/login cancel' : '/login dismiss');
    state.login = null;
    drawLogin();
  }));
  node.append(bar, body, foot);
  bar.append(title);
  return node;
}

export function drawLogin() {
  const node = $('login'), login = state.login;
  node.hidden = !(login && login.text);
  if (node.hidden) return;
  node.querySelector('.bar p').textContent = login.signingIn ? 'Account sign-in' : 'Account status';
  node.querySelector('.body').textContent = login.text;
  node.querySelector('.foot button').textContent = login.signingIn ? 'Cancel' : 'Dismiss';
}

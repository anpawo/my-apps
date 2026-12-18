// The Models panel under Sessions: every connection VCX can run (each Claude and Codex login, Antigravity, the local
// models), grouped by provider, the one this window runs first, with the 5-hour share each has used when its provider
// reports one, drawn as Smart Conduite's planning bars (drive-planner/ui/style.css .bar): the figures over the bar.

import { $, make } from '../dom.js';
import { connectionList } from './accounts.js';
import { usageHue } from './facts.js';
import { post } from './parts.js';
import { WEEK_USED, state } from './state.js';

// How often a shown window reads the accounts and their usage again; the app serves one usage read a minute to all
// windows (quota.rs CACHE_LIFE), so this costs no more calls to the providers.
const REFRESH_MS = 2 * 60 * 1000;
// The 5-hour window first; a plan with none (Antigravity on Ultra) shows its week instead.
const WINDOWS = [['fiveHour', '5h', '5 hours'], ['week', 'wk', 'Week']];
let drawn = '';

function ask() {
  post({ type: 'settings' });
  post({ type: 'quota' });
}

export function modelsPanel() {
  const panel = make('aside');
  panel.id = 'models';
  panel.setAttribute('aria-labelledby', 'models-heading');
  const heading = make('h2');
  heading.id = 'models-heading';
  const count = make('span');
  count.id = 'models-count';
  heading.append(make('span', '', 'Models'), count);
  const list = make('ul');
  list.id = 'models-list';
  list.tabIndex = 0;
  const empty = make('p', '', 'Reading the connections…');
  empty.id = 'models-empty';
  panel.append(heading, empty, list);
  setTimeout(ask);
  setInterval(() => !document.hidden && ask(), REFRESH_MS);
  document.addEventListener('visibilitychange', () => !document.hidden && ask());
  return panel;
}

// The account's share per window, the reset its line names (`40% - reset Thu 18h00`), from any of its lines.
function usage(id) {
  const lines = (state.quota || []).filter(each => each.account === id);
  return WINDOWS.flatMap(([key, label, long]) => lines.map(line => {
    const text = String(line[key] || ''), share = text.match(WEEK_USED);
    return share && { label, share: Number(share[1]), text: `${long}: ${text}` };
  }).filter(Boolean).slice(0, 1));
}

function entries() {
  const known = state.settings;
  if (!known) return null;
  const at = Date.now() / 1000;
  return connectionList(known).map(entry => ({ ...entry, usage: usage(entry.id), limited: entry.availableAfter > at ? entry.availableAfter : null }));
}

// The share on the name's line, its bar under them.
function row(entry) {
  const node = make('li', 'model');
  node.dataset.id = entry.id;
  node.toggleAttribute('data-off', !entry.enabled);
  node.style.setProperty('--provider', `rgb(${window.vcxProviders.named(entry.provider)?.color || '150, 150, 150'})`);
  const line = make('div', 'line');
  line.append(make('span', 'name', entry.name));
  node.append(line);
  const until = entry.limited && new Date(entry.limited * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const used = entry.enabled && entry.usage[0];
  if (used) {
    node.title = used.text;
    node.style.setProperty('--tint', usageHue(used.share));
    const bar = make('span', 'bar'), fill = make('i');
    fill.style.width = `${Math.min(100, used.share)}%`;
    bar.append(fill);
    line.append(make('span', 'said', used.label), make('b', 'share', `${used.share}%`));
    node.append(bar);
  }
  const said = !entry.enabled ? 'Disabled' : until ? `Limited until ${until}` : used ? '' : entry.detail || 'No usage figure';
  if (said) line.append(make('span', 'said', said));
  return node;
}

function group(provider, rows) {
  const own = window.vcxProviders.named(provider);
  const head = make('li', 'models-head', own ? own.label : provider);
  if (own?.local) head.append(make('span', 'local', 'Local'));
  return [head, ...rows.map(row)];
}

export function drawModels() {
  const list = entries();
  const signature = JSON.stringify(list);
  if (signature === drawn) return;
  drawn = signature;
  $('models-empty').hidden = Boolean(list?.length);
  $('models-empty').textContent = list ? 'No model connected' : 'Reading the connections…';
  $('models-count').textContent = list?.length ? String(list.length) : '';
  const ordered = [...(list || [])].sort((a, b) => Number(b.used) - Number(a.used));
  const providers = [...new Set(ordered.map(entry => entry.provider))];
  $('models-list').replaceChildren(...providers.flatMap(provider => group(provider, ordered.filter(entry => entry.provider === provider))));
}

export function modelsDump() {
  return [...document.querySelectorAll('#models-list li')].map(node => node.innerText.trim().split('\n').filter(Boolean).join(' · '));
}

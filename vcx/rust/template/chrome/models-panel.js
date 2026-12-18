// The Models panel under Sessions: every model VCX can run (each Claude and Codex login, Antigravity, the local
// models) and the web models the deep skill asks (Kimi, Grok…), the one this window runs first, each named by its model
// and plan, with the share it has used drawn as Smart Conduite's planning bar (drive-planner/ui/style.css .bar).

import { $, make } from '../dom.js';
import { connectionList } from './accounts.js';
import { usageHue } from './facts.js';
import { post } from './parts.js';
import { WEEK_USED, state } from './state.js';

// How often a shown window reads the accounts and their usage again; the app serves one usage read a minute to all
// windows (quota.rs CACHE_LIFE), so this costs no more calls to the providers.
const REFRESH_MS = 2 * 60 * 1000;
// The 5-hour window first; a plan with none (Ultra) shows its week instead.
const WINDOWS = [['fiveHour', '5h', '5 hours'], ['week', 'wk', 'Week']];
// A web model's line (quota.rs): `7/25 today - reset 00h00`, or `40 today, no cap`.
const WEB = / web$/;
const WEB_CAPPED = /^(\d+)\/(\d+) today/;
const WEB_COUNT = /^(\d+) today/;
const RESET_SPLIT = / - |, /;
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
    return share && { label, value: `${share[1]}%`, share: Number(share[1]), reset: resetOf(text, long) };
  }).filter(Boolean).slice(0, 1))[0] || null;
}

// What a quota line says after its figure (`40% - reset Thu 18h00` is `reset Thu 18h00`), named after its window.
function resetOf(text, window) {
  const rest = text.split(RESET_SPLIT).slice(1).find(part => part.startsWith('reset'));
  return rest ? `${window} ${rest.trim()}` : '';
}

function web(line) {
  const text = String(line.week || ''), capped = text.match(WEB_CAPPED), count = text.match(WEB_COUNT);
  const used = capped ? { label: 'today', value: `${capped[1]}/${capped[2]}`, share: Math.round(100 * capped[1] / capped[2]), reset: resetOf(text, 'Today') }
    : count ? { label: 'today', value: count[1], share: null, reset: resetOf(text, 'Today') } : null;
  return { id: `web:${line.agent}`, title: line.agent.replace(WEB, ''), about: ['Web, ask it in any chat'], enabled: true, used: false, availableAfter: null, state: used ? '' : text, usage: used };
}

function entries() {
  const known = state.settings;
  if (!known) return null;
  const at = Date.now() / 1000;
  const connections = connectionList(known).map(entry => ({ ...entry, usage: usage(entry.id), limited: entry.availableAfter > at ? entry.availableAfter : null }));
  const webs = (state.quota || []).filter(line => !line.account && WEB.test(line.agent)).map(line => ({ ...web(line), limited: null }));
  // A site a session can chat with keeps its own row and takes the day's count the deep skill's line gives it.
  const sites = connections.map(entry => {
    const line = entry.site && webs.find(each => each.title === entry.title);
    return line ? { ...entry, usage: line.usage, state: line.state } : entry;
  });
  const others = webs.filter(each => !sites.some(entry => entry.site && entry.title === each.title));
  return [...sites, ...others].sort((a, b) => Number(b.used) - Number(a.used));
}

// The model and its plan, the share over its bar; under the pointer the account takes the name's place and the reset
// the figures' (no native tooltip in VCX's chrome).
function row(entry) {
  const node = make('li', 'model');
  node.dataset.id = entry.id;
  node.toggleAttribute('data-off', !entry.enabled);
  const line = make('div', 'line');
  line.append(make('span', 'name', entry.title));
  node.append(line);
  const until = entry.limited && new Date(entry.limited * 1000).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  const used = entry.enabled && entry.usage;
  const reset = until ? `Limited until ${until}` : used?.reset;
  if (entry.about.length) line.append(make('span', 'name hover', entry.about.join(' · ')));
  if (reset) line.append(make('span', 'said hover', reset));
  if (used) {
    line.append(make('span', 'said figure', used.label), make('b', 'share figure', used.value));
    if (used.share !== null) {
      node.style.setProperty('--tint', usageHue(used.share));
      const bar = make('span', 'bar'), fill = make('i');
      fill.style.width = `${Math.min(100, used.share)}%`;
      bar.append(fill);
      node.append(bar);
    }
  }
  const said = !entry.enabled ? 'Disabled' : until ? 'Limited' : used ? '' : entry.state;
  if (said) line.append(make('span', `said${reset ? ' figure' : ''}`, said));
  return node;
}

export function drawModels() {
  const list = entries();
  const signature = JSON.stringify(list);
  if (signature === drawn) return;
  drawn = signature;
  $('models-empty').hidden = Boolean(list?.length);
  $('models-empty').textContent = list ? 'No model connected' : 'Reading the connections…';
  $('models-count').textContent = list?.length ? String(list.length) : '';
  $('models-list').replaceChildren(...(list || []).map(row));
}

export function modelsDump() {
  return [...document.querySelectorAll('#models-list li')].map(node => [...node.querySelectorAll('.line > :not(.hover)')].map(part => part.textContent).join(' · '));
}

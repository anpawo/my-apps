// The Models panel under Sessions: every model VCX can run (each Claude and Codex login, Antigravity, the local
// models) and the web models the deep skill asks (Kimi, Grok…), the one this window runs first, each named by its model
// and plan, with the share it has used filling the row's background from the left, as Fleet's RAM and DISK gauges do.

import { $, make } from '../dom.js';
import { connectionList, logo } from './accounts.js';
import { usageHue } from './facts.js';
import { post } from './parts.js';
import { WEEK_USED, state } from './state.js';

// How often a shown window reads the accounts and their usage again; the app serves one usage read a minute to all
// windows (quota.rs CACHE_LIFE), so this costs no more calls to the providers.
const REFRESH_MS = 2 * 60 * 1000;
// The 5-hour window first; a plan with none (Ultra) shows its week instead.
// The week names no window: its share alone stands for it (18/12: "remove the wk").
const WINDOWS = [['fiveHour', '5h'], ['week', '']];
// The row's fill from a fresh account to a spent one: calm green, amber, then coral.
const FILL_STOPS = [[0, [52, 168, 120]], [60, [232, 168, 48]], [100, [232, 84, 64]]];
// A web model's line (quota.rs): `40 today`.
const WEB = / web$/;
const WEB_COUNT = /^(\d+) today/;
// The rows shown at rest, and the room kept under the last one: the panel's padding and border, and the row's shadow.
const FOLDED_ROWS = 3;
const FOLD_MARGIN_PX = 15;
// The last folded height, so a page drawn again starts folded instead of open until its connections are read.
const FOLDED_KEY = 'vcx.models.folded';
let drawn = '';

function ask() {
  post({ type: 'settings' });
  post({ type: 'quota' });
}

export function modelsPanel() {
  const panel = make('aside');
  panel.id = 'models';
  panel.setAttribute('aria-label', 'Models');
  const list = make('ul');
  list.id = 'models-list';
  list.tabIndex = 0;
  const empty = make('p', '', 'Reading the connections…');
  empty.id = 'models-empty';
  panel.append(empty, list);
  try {
    const remembered = localStorage.getItem(FOLDED_KEY);
    if (remembered) panel.style.setProperty('--folded', remembered);
  } catch {}
  opensUnderPointer(panel);
  setTimeout(ask);
  setInterval(() => !document.hidden && ask(), REFRESH_MS);
  document.addEventListener('visibilitychange', () => !document.hidden && ask());
  return panel;
}

// Opened by the pointer really moving over it, not by `:hover`: WebKit keeps a hover from the last time the window was
// used, or sets one where the pointer stands when the window comes back, and the panel opened with no move of his.
function opensUnderPointer(panel) {
  const close = () => delete panel.dataset.open;
  panel.addEventListener('pointermove', event => { if (event.movementX || event.movementY) panel.dataset.open = ''; });
  panel.addEventListener('pointerleave', close);
  window.addEventListener('blur', close);
  document.addEventListener('visibilitychange', () => instantly(panel, close));
}

// A change he did not make with the pointer lands without the slide: a covered window's page runs no transition, so
// one started there (a fold read anew, a page loaded behind others) played when the window came back to the front.
export function instantly(panel, change) {
  panel.style.transition = 'none';
  change();
  panel.getBoundingClientRect();
  panel.style.removeProperty('transition');
}

// The account's share per window, from any of its lines.
function usage(id) {
  const lines = (state.quota || []).filter(each => each.account === id);
  return WINDOWS.flatMap(([key, label]) => lines.map(line => {
    const share = String(line[key] || '').match(WEEK_USED);
    return share && { label, value: `${share[1]}%`, share: Number(share[1]) };
  }).filter(Boolean).slice(0, 1))[0] || null;
}

function today(text) {
  const count = text.match(WEB_COUNT);
  return count ? { label: 'today', value: count[1], share: null } : null;
}

function web(line) {
  const text = String(line.week || ''), used = today(text);
  const title = line.agent.replace(WEB, '');
  // A website no provider file draws (Grok, Gemini, Meta AI) has its logo under its own name, spaces dropped.
  return { id: `web:${line.agent}`, title, logo: `logos/${title.toLowerCase().replace(/\s+/g, '')}.svg`, shown: title, enabled: true, used: false, availableAfter: null, state: used ? '' : text, usage: used };
}

function entries() {
  const known = state.settings;
  if (!known) return null;
  const at = Date.now() / 1000;
  const connections = connectionList(known).map(entry => ({ ...entry, usage: usage(entry.id), limited: entry.availableAfter > at ? entry.availableAfter : null }));
  const webs = (state.quota || []).filter(line => !line.account && WEB.test(line.agent)).map(line => ({ ...web(line), limited: null }));
  // A website a session chats with is one row: its connection, with the day's messages its web line counts.
  const rows = connections.map(entry => ({ entry, line: !entry.usage && webs.find(each => each.title === entry.title) }));
  const merged = rows.map(({ entry, line }) => line ? { ...entry, usage: line.usage, state: line.state } : entry);
  const others = webs.filter(each => !rows.some(({ line }) => line === each));
  return [...merged, ...others].sort((a, b) => Number(b.used) - Number(a.used));
}

export function fillOf(share) {
  const at = Math.min(100, Math.max(0, share));
  const upper = FILL_STOPS.findIndex(([stop]) => stop >= at), [from, low] = FILL_STOPS[Math.max(0, upper - 1)], [to, high] = FILL_STOPS[upper];
  const part = to === from ? 0 : (at - from) / (to - from);
  return `rgb(${low.map((channel, index) => Math.round(channel + (high[index] - channel) * part)).join(' ')})`;
}

// When a limited account comes back, its day named unless it is today (a week's limit read as tonight otherwise).
function limitEnd(at) {
  const time = at.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
  if (at.toDateString() === new Date().toDateString()) return time;
  return `${at.toLocaleDateString([], { weekday: 'short' })} ${time}`;
}

// The provider's logo and whose login it is (Marius, Sam), else its harness (Codex), else its model (Kimi); the share
// tints the row up to its width. The pointer changes nothing in it.
function row(entry) {
  const node = make('li', 'model');
  node.dataset.id = entry.id;
  node.toggleAttribute('data-off', !entry.enabled);
  node.toggleAttribute('data-used', entry.used);
  const line = make('div', 'line');
  if (entry.logo) line.append(logo(entry.logo));
  line.append(make('span', 'name', entry.shown));
  node.append(line);
  const until = entry.limited && limitEnd(new Date(entry.limited * 1000));
  const used = entry.enabled && entry.usage;
  if (used) {
    if (used.label) line.append(make('span', 'said', used.label));
    line.append(make('b', 'share', used.value));
    if (used.share !== null) {
      node.style.setProperty('--tint', usageHue(used.share));
      node.style.setProperty('--fill', fillOf(used.share));
      node.style.setProperty('--share', `${Math.min(100, used.share)}%`);
    }
  }
  const said = !entry.enabled ? 'Disabled' : used ? '' : until ? `Back ${until}` : entry.state;
  if (said) line.append(make('span', 'said', said));
  return node;
}

export function drawModels() {
  const list = entries();
  const signature = JSON.stringify(list);
  if (signature === drawn) return;
  drawn = signature;
  $('models-empty').hidden = Boolean(list?.length);
  $('models-empty').textContent = list ? 'No model connected' : 'Reading the connections…';
  $('models-list').replaceChildren(...(list || []).map(row));
  fold();
}

// At rest the panel shows its first rows (the one in use first); under the pointer it opens to its full 2/5.
function fold() {
  const panel = $('models'), list = $('models-list'), rows = list.children;
  const last = rows[Math.min(rows.length, FOLDED_ROWS) - 1];
  if (!last) return instantly(panel, () => panel.style.removeProperty('--folded'));
  const bottom = last.getBoundingClientRect().bottom + list.scrollTop - panel.getBoundingClientRect().top;
  const height = `${Math.ceil(bottom + FOLD_MARGIN_PX)}px`;
  instantly(panel, () => panel.style.setProperty('--folded', height));
  try { localStorage.setItem(FOLDED_KEY, height); } catch {}
}

export function modelsDump() {
  const told = part => part.matches('.logo') ? part.getAttribute('src').replace(/^logos\/|\.svg$/g, '') : part.textContent;
  return [...document.querySelectorAll('#models-list li')].map(node => [...node.querySelectorAll('.line > *')].map(told).filter(Boolean).join(' · '));
}

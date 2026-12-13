// What the session loaded: skills, hooks, servers, rules and commands.

import { $, make } from '../dom.js';
import { button, icon, post } from './parts.js';
import { tableFilter } from './widgets.js';
import { openSettings } from './settings.js';
import { SETTINGS_LABELS, state } from './state.js';

// An ERRORS line starts with its date, then a colon or a dash.
const RULE_DATE = /^[0-9/, -]+?(: | \u2014 )/;

// The left side: every window's task, then Settings as the composer's box, which opens the Settings sheet.
export function sessionPanel(tasks) {
  const panel = make('aside');
  panel.id = 'session';
  const box = button('b b-outline wide', '', () => openSettings());
  box.id = 'settings-box';
  box.innerHTML = `${icon('settings')}<b>SETTINGS</b>`;
  panel.append(tasks, box);
  return panel;
}

// The commands the composer offers, without the provider's skills or the terminal's own.
function capabilityCommands() {
  const provided = new Set((state.meta.providerCommands || []).map(command => command.name));
  const builtins = state.meta.builtinCommands || [];
  const names = new Set();
  return (window.vcxCatalog ? window.vcxCatalog() : []).filter(command => !(command.source || '').endsWith(' terminal')
    && (!provided.has(command.name) || builtins.includes(command.name.slice(1))) && !names.has(command.name) && names.add(command.name));
}

function byName(left, right) {
  return left.name.localeCompare(right.name, undefined, { numeric: true, sensitivity: 'base' });
}

// Each list as name and detail, a hook's events gathered under its name.
function capabilityItems(title) {
  const meta = state.meta;
  if (title === 'Commands') return capabilityCommands().map(command => ({ name: command.name.slice(1), detail: command.detail || '' })).sort(byName);
  if (title === 'RAG') {
    // The heading each line sits under in its ERRORS file, read by the core.
    const sections = meta.recalledRuleSections || {};
    return (meta.recalledRules || []).map(rule => {
      const date = rule.match(RULE_DATE);
      return { name: sections[rule] || 'ERRORS line', detail: date ? rule.slice(date[0].length) : rule, rule };
    });
  }
  const items = (({ Hooks: meta.hooks, Skills: meta.skills, MCP: meta.mcp, Instructions: meta.instructions })[title] || []).map(value => {
    const parts = value.split(' · '), name = parts[0];
    const summary = parts.slice(1).filter(part => title !== 'Hooks' || part !== 'trusted').join(' · ');
    if (title === 'Instructions') return { name: value.split('/').pop(), detail: value };
    if (title === 'Skills') return { name, detail: ((meta.providerCommands || []).find(command => command.name === `/${name}`) || {}).detail || 'Provider skill' };
    return { name, detail: summary || (title === 'Hooks' ? 'Provider hook' : 'Configured MCP server') };
  });
  if (title !== 'Hooks') return items;
  const grouped = [];
  for (const item of items) {
    const known = grouped.find(other => other.name === item.name);
    if (known) known.detail += `\n\n${item.detail}`;
    else grouped.push({ ...item });
  }
  return grouped;
}

function capabilityCount(title) {
  const meta = state.meta;
  const listed = { Skills: meta.skills, MCP: meta.mcp, Instructions: meta.instructions, RAG: meta.recalledRules }[title];
  return listed ? listed.length : capabilityItems(title).length;
}

export function drawSession() {
  for (const card of $('settings').querySelectorAll('.card[data-count]')) {
    const count = String(capabilityCount(card.dataset.card));
    card.dataset.count = count;
    const digits = card.querySelector('.num > span');
    if (digits) digits.textContent = count;
  }
  const id = state.meta.threadID;
  const copy = $('session-id');
  copy.disabled = !id;
}

function itemRow(title, item) {
  const row = make('div', 'item');
  row.append(make('b', 'name', item.name));
  if (title === 'Hooks') {
    for (const detail of item.detail.split('\n\n')) {
      const line = make('div', 'line');
      line.append(make('span', '', detail.split(' · ')[0]));
      if (detail.split(' · ').includes('disabled')) line.append(make('span', 'off', 'disabled'));
      row.append(line);
    }
  } else if (item.detail) row.append(make('p', 'detail', item.detail));
  if (title === 'Instructions') row.addEventListener('click', () => post({ type: 'open', href: item.detail }));
  return row;
}

// 34 pt round, raised, its cross 17.5 pt.
export function roundButton(label, action) {
  const node = button('round react', '', action);
  node.innerHTML = icon('close');
  node.ariaLabel = label;
  return node;
}

// A panel of the sheet: the list with its search, which keeps what was typed while the
// session changes under it; a long text shows whole under the pointer.
export function capabilityList(title) {
  const typed = $('settings').querySelector(`.panel[data-tab="${title}"] .find input`)?.value || '';
  const find = make('label', 'find');
  find.innerHTML = '<input type="search">';
  const input = find.querySelector('input');
  input.placeholder = `Search ${(SETTINGS_LABELS[title] || title).toLowerCase()}`;
  input.value = typed;
  const items = capabilityItems(title).sort(byName).map(item => ({ ...item, el: itemRow(title, item) }));
  const list = make('div', 'items');
  list.append(...items.map(item => item.el));
  const none = make('p', 'none');
  const block = make('div', 'cap');
  block.append(find, list, none);
  tableFilter({ find, at: null, rows: items, text: item => `${item.name} ${item.detail}`, show: (item, on) => { item.el.hidden = !on; } });
  const tell = () => {
    const empty = !items.some(item => !item.el.hidden);
    none.hidden = !empty;
    none.textContent = input.value ? 'No matches' : title === 'RAG' ? 'No ERRORS line sent yet' : 'None reported';
  };
  input.addEventListener('input', tell);
  if (typed) input.dispatchEvent(new Event('input'));
  tell();
  return [block];
}

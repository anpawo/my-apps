// The Shortcuts tab: each key, changed in place.

import { $, make } from '../dom.js';
import { part } from './fields.js';
import { keysPanel, sheet } from './state.js';

// What the Keys panel says on a group's band: what the picked shortcut waits for.
const KEYS_HINTS = { picked: 'Click its keys or its name', keys: 'Press the new keys, \u232b for its own', click: 'Click here with the new keys held', name: 'Return keeps it, empty for its own' };

// The keyboard shortcuts (WT-121), a block per group. A click picks a row; in the picked row a click on the keys
// records new ones, and a click on the name edits it.
export function shortcutRows() {
  const groups = window.vcxKeys.groups, picked = keysPanel.picked;
  return groups.map(([title, rows]) => {
    const here = rows.find(row => row.id === picked);
    const hint = here ? keysPanel.said || KEYS_HINTS[keysPanel.editing === 'keys' && here.kind === 'click' ? 'click' : keysPanel.editing || 'picked'] : undefined;
    return part(title, rows.map(shortcutRow), hint);
  });
}

function shortcutRow(row) {
  const picked = keysPanel.picked === row.id, editing = picked && keysPanel.editing;
  const node = make('div', 'shortcut');
  node.dataset.id = row.id;
  node.setAttribute('aria-selected', String(picked));
  // A picked row's halves are buttons of their own; the row itself is the button until then.
  if (!picked) {
    node.role = 'button';
    node.tabIndex = 0;
    node.addEventListener('keydown', event => (event.key === 'Enter' || event.key === ' ') && (event.preventDefault(), pickShortcut(row.id)));
  }
  const caps = make(picked ? 'button' : 'span', 'caps');
  if (editing === 'keys') caps.append(make('span', 'recording', '\u2026'));
  else caps.append(...window.vcxKeys.caps(row.keys).map(key => make('kbd', '', key)));
  const action = editing === 'name' ? make('input', 'action') : make(picked ? 'button' : 'span', 'action', row.name);
  if (editing === 'name') {
    action.value = row.name;
    action.spellcheck = false;
    action.setAttribute('aria-label', 'Shortcut name');
    action.addEventListener('blur', () => keysPanel.editing === 'name' && nameShortcut(row.id, action.value));
  }
  for (const half of [caps, action]) if (half.tagName === 'BUTTON') half.type = 'button';
  node.append(caps, action);
  node.addEventListener('click', event => {
    event.stopPropagation();
    if (!picked) pickShortcut(row.id);
    else if (event.target.closest('.caps')) pickShortcut(row.id, 'keys');
    else if (event.target.closest('.action')) pickShortcut(row.id, 'name');
  });
  return node;
}

export function drawKeys() {
  const panel = $('settings').querySelector('.panel[data-tab="Keys"]');
  const held = panel.contains(document.activeElement) && document.activeElement.closest('.shortcut');
  panel.replaceChildren(...shortcutRows());
  const row = keysPanel.picked ? panel.querySelector(`.shortcut[data-id="${keysPanel.picked}"]`) : held && panel.querySelector(`.shortcut[data-id="${held.dataset.id}"]`);
  const field = row && (row.querySelector('input') || (keysPanel.editing === 'keys' ? row.querySelector('.caps') : row.querySelector('button') || row));
  if (!field) return;
  field.focus();
  if (field.tagName === 'INPUT') field.select();
}

// Picks a row, or none; `editing` starts the change of its keys or of its name. While one is changed, every key and
// press goes through `changeShortcut` first (keys.js).
export function pickShortcut(id, editing = null) {
  const was = keysPanel.picked || keysPanel.editing;
  Object.assign(keysPanel, { picked: id, editing: id && editing, said: '' });
  window.vcxKeys.record(keysPanel.editing ? changeShortcut : null);
  if (sheet.open && (id || was)) drawKeys();
}

function nameShortcut(id, name) {
  keysPanel.editing = null;
  window.vcxKeys.change(id, { name: name.trim() });
  pickShortcut(id);
}

// False leaves the event to the page; anything else keeps it from every other script.
function changeShortcut(event) {
  const { picked: id, editing } = keysPanel, row = event.target.closest?.('.shortcut');
  const inside = row && row.dataset.id === id;
  const bare = !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey;
  if (event.type === 'mousedown' && !inside) {
    // A press elsewhere ends the change, a typed name kept, and acts as it would.
    if (editing === 'name') nameShortcut(id, $('settings').querySelector('.shortcut input').value);
    pickShortcut(row ? id : null);
    return false;
  }
  if (editing === 'name') {
    if (event.type !== 'keydown' || !bare || !['Enter', 'Escape'].includes(event.key)) return false;
    if (event.key === 'Enter') nameShortcut(id, $('settings').querySelector('.shortcut input').value);
    else pickShortcut(id);
    return true;
  }
  if (event.type === 'click' && !inside) return false;
  if (event.type === 'keydown' && bare && event.key === 'Escape') return pickShortcut(id), true;
  const keys = event.type === 'keydown' && bare && event.key === 'Backspace' ? '' : window.vcxKeys.recorded(id, event);
  if (keys === null) return true;
  keysPanel.said = keys && window.vcxKeys.refusal(id, keys);
  if (keysPanel.said) return drawKeys(), true;
  window.vcxKeys.change(id, { keys });
  pickShortcut(id);
  return true;
}

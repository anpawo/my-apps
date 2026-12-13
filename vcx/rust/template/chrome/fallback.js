// The Fallback tab: the order accounts take over in.

import { make } from '../dom.js';
import { icon, post } from './parts.js';
import { rankList } from './widgets.js';
import { command } from './popovers.js';
import { capitalized, part, waiting } from './fields.js';
import { usagePill, usedShare } from './accounts.js';
import { READ_BACK_MS, shared, sheet, state } from './state.js';

// The conversation a new turn is handed.
const RECENT_KB = 48;
const MS_PER_SECOND = 1000;

// A resting account whose 5-hour share passes its week's rests on the 5-hour limit: that share is the one it shows.
function fallbackUsage(account) {
  const week = usedShare(account.id, 'week'), hours = usedShare(account.id, 'fiveHour');
  const resting = (account.availableAfter || 0) * MS_PER_SECOND > shared.clock();
  if (resting && hours !== null && (week === null || hours > week)) return usagePill(hours, '5h');
  return week === null ? '' : usagePill(week, 'wk');
}

// The fallback order (WT-040): a drop saves it through `/fallback`, then reads it back.
export function fallbackSettings() {
  const known = state.settings;
  if (!known || !known.fallbackOrder) return waiting('Reading the accounts…');
  // What a fallback may pick: his enabled Claude and Codex accounts. The rest runs only in a window set to it.
  const chained = account => account.enabled && window.vcxProviders.named(account.provider)?.signIn;
  const place = (account, index) => {
    const row = make('div', 'place'), item = make('div', 'item'), week = fallbackUsage(account), ranked = index !== undefined;
    item.dataset.id = account.id;
    item.classList.toggle('off', !account.enabled);
    if (ranked) item.innerHTML = icon('grip', 'grip');
    item.append(make('b', '', account.name), make('span', 'kind', capitalized(account.provider)));
    if (!account.enabled) item.append(make('span', 'state', 'Disabled'));
    else if (week) item.append(week);
    if (ranked) {
      item.insertAdjacentHTML('beforeend', icon('grip', 'grip'));
      row.append(make('span', 'num', String(index + 1)));
    }
    row.append(item);
    return row;
  };
  const list = make('div', 'rank'), others = make('div', 'rank fixed');
  list.append(...known.fallbackOrder.filter(chained).map((account, index) => place(account, index)));
  others.append(...known.fallbackOrder.filter(account => !chained(account)).map(account => place(account)));
  // The saved order names every account: those outside the chain keep their places after it.
  rankList(list, { change: items => saveFallbackOrder([...items, ...others.querySelectorAll('.item')].map(item => item.dataset.id)) });
  return [
    part('Order', [list], 'Drag to reorder'),
    part('Outside the chain', [others], 'Manual change only'),
    part('', [make('p', 'about', `When an account reaches its usage limit mid-turn, the next enabled account down this list takes the last prompt, with up to ${RECENT_KB} KB of the recent conversation. A window set to one provider tries that provider's accounts first.`)]),
  ];
}

function saveFallbackOrder(ids) {
  sheet.pendingOrder = ids;
  state.settings = ordered(state.settings);
  command(`/fallback ${ids.join(' ')}`);
  setTimeout(() => post({ type: 'settings' }), READ_BACK_MS);
}

// Until the core sends the order he dropped, that order stands over what it sends.
export function ordered(settings) {
  const ids = sheet.pendingOrder;
  if (!ids || !settings || !settings.fallbackOrder) return settings;
  if (settings.fallbackOrder.map(account => account.id).join() === ids.join()) {
    sheet.pendingOrder = null;
    return settings;
  }
  const place = account => (ids.includes(account.id) ? ids.indexOf(account.id) : ids.length);
  return { ...settings, fallbackOrder: [...settings.fallbackOrder].sort((a, b) => place(a) - place(b)) };
}

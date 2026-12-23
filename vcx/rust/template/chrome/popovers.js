// The quota and model popovers of the bar.

import { $, make } from '../dom.js';
import { button, post } from './parts.js';
import { table } from './widgets.js';
import { effectiveEffort } from './facts.js';
import { showCommands } from './settings.js';
import { shared, state } from './state.js';

const POPOVER_GAP_PX = 6;
const POPOVER_CLOSE_MS = 140;
// The provider whose models the model picker lists; the session switches only once one of them is picked.
let previewed = null;

export function toggle(kind) {
  shared.popover = shared.popover === kind ? null : kind;
  previewed = null;
  drawPopover();
}

export function openQuota(usage) {
  if (usage) post({ type: 'refresh', what: 'usage' });
  if (shared.popover !== 'quota') post({ type: 'quota' });
  toggle('quota');
}

export function command(text) {
  post({ type: 'command', text });
  shared.popover = null;
  drawPopover();
  document.dispatchEvent(new CustomEvent('vcx:command', { detail: text }));
}

// The permission chip opens the composer's palette on its command.
export function statusCommand(text) {
  shared.popover = null;
  drawPopover();
  showCommands(text, true);
}

function heading(text) {
  return make('p', 'heading', text);
}

// The quota of the account this window runs on, then the deep skill's web prompts (no account).
function quotaPanel() {
  const own = state.quotaAccount;
  const lines = (state.quota || []).filter(line => !own || !line.account || line.account === own);
  const panel = [make('p', 'vcx-title', 'Quota on this Mac')];
  if (!lines.length) panel.push(make('p', 'loading', 'Loading…'));
  else {
    const grid = make('table', 'vcx-table');
    grid.append(make('thead'), make('tbody'));
    table(grid)(lines.map(line => ({ Agent: line.agent, '5 hours': line.fiveHour, Week: line.week })));
    // The deep skill's web prompts apart from the agents on this Mac.
    const firstWeb = lines.findIndex(line => line.agent.endsWith(' web'));
    if (firstWeb > 0) grid.tBodies[0]?.rows[firstWeb]?.classList.add('web-first');
    panel.push(grid);
  }
  panel.push(button('link', "Change this window's model…", () => toggle('model')));
  return panel;
}

// What `listed` offers, for the model picker and the Settings sheet: its models (each kind's newest; an older one stays
// listed while it is the one in use), the command picking one (it keeps the effort in use when the model has it, else
// its default) and the efforts of the model in use.
export function modelOffer(listed) {
  const meta = state.meta, current = window.vcxProviders.nameOf(meta);
  const catalog = listed === current ? meta : (meta.providerModels || {})[listed] || {};
  const aliases = catalog.modelAliases || {}, defaults = catalog.modelDefaultEfforts || {}, effortsOf = id => (catalog.modelEfforts || {})[id] || (catalog.modelEfforts || {})[aliases[id]] || [];
  const all = catalog.models || [], latest = catalog.latestModels || all;
  const inUse = listed === current ? all.find(id => id === meta.model || aliases[id] === meta.model) : undefined;
  const resolved = id => aliases[id] && aliases[id] !== id ? aliases[id] : '';
  const pick = id => {
    const efforts = effortsOf(id), effort = effectiveEffort(meta);
    const kept = efforts.includes(effort) ? effort : defaults[id] || defaults[resolved(id)] || efforts[0];
    return `/model ${listed} ${id}${efforts.length ? ` ${kept}` : ''}`;
  };
  const efforts = listed === current ? (meta.modelEfforts || {})[meta.model] || (inUse ? effortsOf(inUse) : []) : [];
  return { models: inUse && !latest.includes(inUse) ? [...latest, inUse] : latest, inUse, resolved, pick, efforts, own: catalog.defaultModel || '' };
}

// Every provider, model and effort as a click away, so no command is typed: a provider lists its models (the last ones
// any session saw) and picking one switches the session.
function modelPanel() {
  const meta = state.meta, current = window.vcxProviders.nameOf(meta), listed = previewed || current, offer = modelOffer(listed);
  const choice = (label, chosen, action) => {
    const node = button('choice', label, action);
    node.setAttribute('aria-pressed', String(chosen));
    return node;
  };
  const providers = make('div', 'choices');
  providers.append(...window.vcxProviders.all.map(({ name, label }) => choice(label, name === listed, () => {
    previewed = name;
    drawPopover();
  })));
  const panel = [heading('PROVIDER'), providers, heading('MODEL')];
  if (!offer.models.length && listed === current) panel.push(make('p', 'loading', 'Loading…'));
  else if (!offer.models.length) {
    // No session has listed this provider's models yet: they come once it runs.
    const { label } = window.vcxProviders.named(listed);
    const row = choice('', false, () => post({ type: 'command', text: `/model ${listed}` }));
    row.classList.add('model-row');
    row.append(make('span', 'name', `Switch to ${label}`));
    panel.push(row);
  }
  for (const id of offer.models) {
    const resolved = offer.resolved(id);
    const row = choice('', id === offer.inUse, () => command(offer.pick(id)));
    row.classList.add('model-row');
    row.append(make('span', 'name', resolved ? window.vcxModels.name(resolved) : id));
    if (resolved) row.append(make('span', 'own', id));
    panel.push(row);
  }
  if (offer.efforts.length) {
    const row = make('div', 'choices');
    row.append(...offer.efforts.map(effort => choice(effort, effort === effectiveEffort(meta), () => command(`/effort ${effort}`))));
    panel.push(heading('EFFORT'), row);
  }
  return panel;
}

const PANELS = { model: modelPanel, quota: quotaPanel };
const ANCHORS = { model: 'model', quota: 'tokens' };

let closing = null;

// It fades where it stands, already out of reach of a click.
function hide(layer) {
  if (layer.hidden || closing) return;
  const gone = () => {
    closing = null;
    layer.hidden = true;
    layer.replaceChildren();
  };
  layer.inert = true;
  const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
  // A hidden page draws no frames: the fade would wait and play once it shows.
  if (document.hidden) return gone();
  closing = layer.animate({ opacity: [1, 0], ...(still ? {} : { scale: [1, .97], translate: ['0 0', '0 4px'] }) }, { duration: POPOVER_CLOSE_MS, easing: 'ease-out' });
  closing.onfinish = gone;
}

// The single pick's list, opened above its chip: the status bar sits at the window's foot.
export function drawPopover() {
  const layer = $('popover');
  for (const node of $('chips').querySelectorAll('[aria-expanded]')) node.ariaExpanded = 'false';
  if (!shared.popover) return hide(layer);
  closing?.cancel();
  closing = null;
  layer.inert = false;
  layer.hidden = false;
  const anchor = $('chips').querySelector(`[data-chip="${ANCHORS[shared.popover]}"]`) || $('chips');
  anchor.ariaExpanded = 'true';
  layer.dataset.kind = shared.popover;
  layer.replaceChildren(...PANELS[shared.popover]());
  const box = anchor.getBoundingClientRect();
  layer.style.setProperty('left', `${Math.max(POPOVER_GAP_PX, Math.min(box.left, innerWidth - layer.offsetWidth - POPOVER_GAP_PX))}px`);
  layer.style.setProperty('bottom', `${innerHeight - box.top + POPOVER_GAP_PX}px`);
}

export function close(event) {
  if (!shared.popover || event.target.closest('#popover')) return;
  shared.popover = null;
  drawPopover();
}

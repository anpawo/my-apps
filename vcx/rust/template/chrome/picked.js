// The model or effort he just picked, in its chip from the click on: the worker confirms it in milliseconds, but a change
// of provider starts an agent, and the chip kept the old model until then.

import { effectiveEffort } from './facts.js';
import { state } from './state.js';

// A pick no state confirms gives its place back to what the session runs.
const PICK_WAIT_MS = 20_000;
// A change quicker than this shows no spinner.
export const PICK_SPINNER_MS = 300;
let pick = null;

const notices = () => [...state.rows.values()].filter(row => row.kind === 'notice').length;

function asked(text) {
  const [verb, ...words] = text.trim().split(/\s+/), meta = state.meta, current = window.vcxProviders.nameOf(meta);
  if (verb === '/effort' && words.length === 1) return { provider: current, model: meta.model, effort: words[0] };
  const [provider, model, effort] = words;
  if (verb !== '/model' || !model || !window.vcxProviders.named(provider)) return null;
  const { models = [], modelAliases = {}, modelEfforts = {} } = provider === current ? meta : (meta.providerModels || {})[provider] || {};
  // Anything else opens a menu or is refused; the alias is what the session will name itself after.
  const complete = models.includes(model) && (effort ? (modelEfforts[model] || []).includes(effort) : !(modelEfforts[model] || []).length);
  return complete ? { provider, model: modelAliases[model] || model, alias: model, effort } : null;
}

function taken({ provider, model, alias, effort }) {
  const meta = state.meta;
  return window.vcxProviders.nameOf(meta) === provider && [model, alias].includes(meta.model) && (!effort || effectiveEffort(meta) === effort);
}

// Whether `text` picks a model the chip can already show; during a turn the change waits, and a notice says so.
export function pickCommand(text) {
  const wanted = state.meta.busy ? null : asked(text);
  if (!wanted) return false;
  pick = taken(wanted) ? null : { ...wanted, at: performance.now(), notices: notices() };
  return true;
}

export function pickedModel() {
  if (!pick) return null;
  const { ready, changing } = state.meta, waited = performance.now() - pick.at;
  const refused = ready && !changing && notices() > pick.notices;
  if (taken(pick) || refused || waited > PICK_WAIT_MS) return void (pick = null);
  return { text: window.vcxModels.name(pick.model) + (pick.effort ? ` - ${pick.effort}` : ''), loading: waited >= PICK_SPINNER_MS };
}

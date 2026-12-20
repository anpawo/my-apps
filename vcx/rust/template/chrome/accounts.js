// The Accounts tab: each connection with its usage, and the one added.

import { make } from '../dom.js';
import { usageHue } from './facts.js';
import { modelOffer } from './popovers.js';
import { redrawSettings } from './settings.js';
import { act, block, capitalized, choice, entry, fact, options, part, removal, waiting } from './fields.js';
import { drawLogin } from './login.js';
import { sheet, state, WEEK_USED } from './state.js';

// The share an account's quota line reads for one window (`week`, `fiveHour`); none for a dash or a problem.
export function usedShare(id, window) {
  const used = (state.quota || []).map(line => line.account === id && String(line[window] || '').match(WEEK_USED)).find(Boolean);
  return used ? Number(used[1]) : null;
}

// A share as the usage pill tells it: `40% wk`, in the pill's hue for that share.
export function usagePill(share, label) {
  const pill = make('span', 'band-side week', `${share}% ${label}`);
  pill.style.setProperty('--tint', usageHue(share));
  return pill;
}

// Whose login it is, from the name he gave it (`Sam's Claude` is Sam's); a name that says no one stays whole.
const OWNER = /^(.+?)['’]s?\s/;

function ownerOf(name) {
  return String(name || '').match(OWNER)?.[1] || name || '';
}

// Whose each login is, by its id, told only where one provider has several logins (his Claude and Sam's): a lone
// login needs no name to tell it apart.
function owners(accounts = []) {
  const shared = provider => accounts.filter(account => account.provider === provider).length > 1;
  return Object.fromEntries(accounts.map(account => [account.id, shared(account.provider) ? ownerOf(account.name) : '']));
}

// A connection's logo; one the page lacks leaves no broken picture.
export function logo(src) {
  const img = make('img', 'logo');
  img.alt = '';
  img.addEventListener('error', () => img.remove());
  img.src = src;
  return img;
}

function weekUsage(id) {
  const share = usedShare(id, 'week');
  return share === null ? '' : usagePill(share, 'wk');
}

// What he changed on a connection that is no login (Qwen, a server he added, Antigravity), by its id.
function kept(known, id) {
  return (known.connections || {})[id] || {};
}

// A closed block's band: the logo, the name (a login's harness, any other connection's own name) and whose it is.
function heading(src, label, owner) {
  const node = make('span', 'who');
  if (src) node.append(logo(src));
  node.append(make('span', '', label));
  if (owner) node.append(make('span', 'owner', owner));
  return node;
}

// One block of the Accounts tab, whatever it connects to (a Claude or Codex login, a token, a local model,
// Antigravity): closed, only its band (logo, name, owner, usage); open, its provider and `told`, its name, the
// `settings` that are its own, its state and its deletion, each changed through the same `/account` command.
function connection({ id, name, label = name, owner = '', logo: src = '', provider, enabled, side, told, settings = [], used = false }) {
  const node = block(id, heading(src, label, owner), enabled ? side : 'Disabled', [], [
    fact('Provider', provider), ...told,
    entry('Name', { value: name, verb: 'Rename' }, typed => typed && typed !== name && `/account rename ${id} ${typed}`),
    ...settings,
    options('State', [['Enabled', enabled, `/account enable ${id}`], ['Disabled', !enabled, `/account disable ${id}`]]),
    removal(name, `/account remove ${id}`),
  ]);
  node.classList.toggle('in-use', used);
  node.classList.add('connection');
  return node;
}

function login(account, known, owner) {
  const own = window.vcxProviders.named(account.provider), signIn = own?.signIn;
  return { ...account, label: own?.harness || own?.label || capitalized(account.provider), owner, logo: own?.logo || '', provider: capitalized(account.provider), side: weekUsage(account.id), used: account.id === known.accountId, told: [
    signIn && fact('Account', account.tokenEnding ? `Token …${account.tokenEnding}` : account.signedIn || 'Not signed in'),
    account.model && fact('Default model', window.vcxModels.name(account.model)),
  ].filter(Boolean), settings: [defaultModel(account)] };
}

// The model the login's windows open on, picked among its provider's models as the model picker lists them.
function defaultModel(account) {
  const offer = modelOffer(account.provider), set = account.model || '';
  const models = set && !offer.models.includes(set) ? [...offer.models, set] : offer.models;
  if (!models.length) return entry('Default model', { value: set, placeholder: 'Provider default' }, typed => typed !== set && `/account model ${account.id} ${typed || 'default'}`);
  // The provider's own default as its catalog names it now (Claude's `default` alias, Codex's `isDefault`, Antigravity's first model).
  const own = offer.own && window.vcxModels.name(offer.resolved(offer.own) || offer.own);
  return options('Default model', [[own ? `Default: ${own}` : 'Default', !set, `/account model ${account.id} default`],
    ...models.map(id => [window.vcxModels.name(offer.resolved(id) || id), id === set, `/account model ${account.id} ${id}`])]);
}

// What a provider's own blocks and rows are made of (`connections` and `add` in its file).
function kit() {
  return { meta: state.meta || {}, kept, fact, entry, choice, act, weekUsage, defaultModel };
}

// Every connection as plain facts, for the Models panel: what the Accounts tab draws, without its rows. `title` is
// the model and its plan (`Claude Ultra`), `about` what the hover tells (his name for it, who it is signed in as).
export function connectionList(known) {
  const none = () => null, facts = { meta: state.meta || {}, kept, fact: (label, value) => ({ label, value }), entry: none, choice: none, act: none, weekUsage: none, defaultModel: none };
  const label = name => window.vcxProviders.named(name)?.label || capitalized(name);
  const titled = (name, plan) => [label(name), plan].filter(Boolean).join(' ');
  const whose = owners(known.accounts);
  const logins = (known.accounts || []).map(account => {
    const who = account.tokenEnding ? `Token …${account.tokenEnding}` : account.signedIn;
    return { id: account.id, title: titled(account.provider, account.plan), about: [account.name, who].filter(Boolean), enabled: account.enabled !== false,
      logo: window.vcxProviders.named(account.provider)?.logo || '', shown: whose[account.id] || window.vcxProviders.named(account.provider)?.harness || titled(account.provider, account.plan),
      used: account.id === known.accountId, availableAfter: account.availableAfter || null, state: who ? '' : 'Not signed in' };
  });
  const others = window.vcxProviders.all.flatMap(provider => provider.connections(known, facts).map(connection => {
    const told = Object.fromEntries((connection.told || []).filter(Boolean).map(fact => [fact.label, fact.value]));
    const model = told.Model && window.vcxModels.name(told.Model);
    const signIn = 'Account' in told;
    const title = connection.title || model || (signIn ? titled(provider.name, (known[provider.name] || {}).plan) : connection.name);
    const about = connection.title ? [] : [connection.name, told.Account].filter(Boolean);
    // No hover that would only repeat the row's name (a website's).
    return { id: connection.id, title, about: about.join() === title ? [] : about, logo: provider.logo, shown: provider.harness || title,
      enabled: connection.enabled !== false, availableAfter: null, state: provider.local ? 'Local' : signIn && told.Account === 'Not signed in' ? 'Not signed in' : '',
      used: connection.id === known.accountId || (connection.id === provider.name && window.vcxProviders.nameOf(state.meta || {}) === provider.name) };
  }));
  return [...logins, ...others];
}

export function accountSettings() {
  const known = state.settings;
  if (!known) return waiting('Reading the accounts…');
  const whose = owners(known.accounts);
  const theirs = provider => provider.connections(known, kit()).map(each => ({ ...each, logo: provider.logo }));
  const parts = [...(known.accounts || []).map(account => login(account, known, whose[account.id])), ...window.vcxProviders.all.flatMap(theirs)].map(connection);
  if (state.login) parts.push(signInStatus(state.login));
  parts.push(addConnection());
  return parts;
}

// The sign-in's words inside the sheet, which covers the one above the composer: what a sign-in says, and its way out.
function signInStatus(login) {
  return part(login.signingIn ? 'Account sign-in' : 'Account status', [
    make('p', 'about said', login.text),
    choice(login.signingIn ? 'Cancel' : 'Dismiss', '', () => {
      act(login.signingIn ? '/login cancel' : '/login dismiss');
      state.login = null;
      drawLogin();
      redrawSettings();
    }),
  ]);
}

// The one way in, under everything: a subscription by sign-in or by a token, a local model behind a URL, or a
// connection VCX comes with again once he deleted it.
function addConnection() {
  const providers = window.vcxProviders.all, subscriptions = providers.filter(({ signIn }) => signIn);
  if (!sheet.adding) {
    return part('Add', [choice('Add model or connection', `${subscriptions.map(({ label }) => label).join(', ')} or a local URL`, () => {
      sheet.adding = true;
      redrawSettings();
    })]);
  }
  return part('Add', [
    ...subscriptions.map(({ name, label }) => choice(`${label} account`, 'Subscription sign-in', () => act(`/login ${name}`))),
    ...subscriptions.filter(({ tokenHint }) => tokenHint).map(({ name, label, tokenHint }) => entry(`${label} token`, { placeholder: tokenHint, verb: 'Add', secret: true }, token => token && `/login ${name} ${token}`)),
    ...providers.flatMap(provider => provider.add(kit())),
    ...providers.filter(({ name, signIn }) => !signIn && kept(state.settings || {}, name).removed).map(({ name, label }) => choice(label, 'Built into VCX', () => act(`/account add ${name}`))),
    choice('Cancel', '', () => {
      sheet.adding = false;
      redrawSettings();
    }),
  ], 'Choose one');
}

// The `/` commands and what each can be given.

import { input } from './layout.js';
import { caretWord } from './text.js';
import { shared } from './state.js';

const PROVIDERS = window.vcxProviders.all;
// The commands VCX itself runs: name, what it does, takes an argument.
const APP_COMMANDS = [
  ['model', 'Choose provider, model, and reasoning effort', true],
  ['account', 'Use, enable, disable, or rename a subscription account', true], ['perms', 'Choose bypass / YOLO or ask for approval', true],
  ['dir', 'Change the working directory', true], ['resume', 'Choose a saved conversation', true],
  ['effort', 'Set reasoning effort for the active model', true], ['reconnect', 'Reconnect the current conversation', false],
  ['login', `Add a ${window.vcxProviders.anyOf(({ signIn }) => signIn)} subscription, or cancel sign-in`, true],
  ...PROVIDERS.filter(({ settingsCommand }) => settingsCommand).map(({ settingsCommand }) => [...settingsCommand, true]),
  ['skills', 'List provider skills; add reload to refresh', false], ['repo', 'Show repository and branch', false],
  ['quit', 'Save and close this instance', false],
];

// Dictation ends a lone "/sm" with a period ("/sm."), which matched no command.
const undictated = text => (text.startsWith('/') && !/\s/.test(text) ? text.replace(/[.,!?;:]+$/, '') : text);

// How often each command was run from any window, so the ones he uses lead the list, as the opener ranks apps.
const USED_KEY = 'vcx.commands.used';
// What leads until his own use says otherwise.
const COMMON = ['/model', '/compact', '/resume', '/effort'];

function uses() {
  try { return JSON.parse(localStorage.getItem(USED_KEY)) || {}; } catch { return {}; }
}

export function noteUse(text) {
  const word = text.split(/\s/, 1)[0];
  const known = catalog().find(command => command.name === word || command.insert.trim() === word);
  if (!known) return;
  const used = uses();
  used[known.name] = (used[known.name] || 0) + 1;
  try { localStorage.setItem(USED_KEY, JSON.stringify(used)); } catch {}
}

// Whether VCX answers `text` itself: no message row comes for it.
export function runsHere(text) {
  const name = text.split(/\s/, 1)[0].replace(/^\/(vcx:)?/, '');
  return text.startsWith('/') && APP_COMMANDS.some(([own]) => own === name);
}

export function commandAt() {
  const text = input.value;
  const trimmed = text.replace(/^\n+|\n+$/g, '');
  const atEnd = input.selectionStart === text.length && input.selectionEnd === text.length;
  if (trimmed.startsWith('/') && !trimmed.includes('\n') && atEnd) {
    return { start: text.indexOf('/'), end: text.length, query: undictated(trimmed), whole: true };
  }
  const word = caretWord('/');
  return word && { start: word.start, end: word.end, query: undictated(word.word), whole: false };
}

function provider() {
  return window.vcxProviders.nameOf(shared.meta);
}

export function catalog() {
  const commands = APP_COMMANDS.map(([name, detail, argument]) => ({ name: `/${name}`, detail, source: 'vcx', insert: `/${name}${argument ? ' ' : ''}` }));
  for (const command of shared.meta.providerCommands || []) {
    if (command && typeof command.name === 'string') commands.push({ name: command.name, detail: command.detail || '', source: command.source || shared.meta.providerLabel || '', insert: command.insert || command.name, options: command.options || [] });
  }
  return commands;
}

window.vcxCatalog = catalog;

// Exact names first, then names that start with the query, then names and details that hold it; the most used first in each.
export function commandOptions(query) {
  const space = query.indexOf(' ');
  if (space >= 0) return argumentOptions(query.slice(0, space).replace('/vcx:', '/'), query.slice(space + 1).toLowerCase(), query.toLowerCase());
  const lower = query.toLowerCase();
  const needle = lower.replace('/vcx:', '/');
  const rank = command => {
    const name = command.name.toLowerCase();
    const insert = command.insert.trim().toLowerCase();
    if (name === needle || insert === lower) return 0;
    if (name.startsWith(needle) || insert.startsWith(lower)) return 1;
    return name.includes(needle) ? 2 : 3;
  };
  const names = new Set(), used = uses();
  const common = ({ name }) => (COMMON.indexOf(name) + 1) || COMMON.length + 1;
  return catalog()
    .filter(command => needle === '/' || command.name.toLowerCase().includes(needle) || command.insert.toLowerCase().startsWith(lower) || command.detail.toLowerCase().includes(needle.slice(1)))
    .filter(command => !names.has(command.name.toLowerCase()) && names.add(command.name.toLowerCase()))
    .map(command => [rank(command), command])
    .sort(([a, first], [b, second]) => a - b || (used[second.name] || 0) - (used[first.name] || 0) || common(first) - common(second))
    .map(([, command]) => command);
}

function argumentOptions(verb, argument, query) {
  const option = (value, detail, label, current) => ({ name: label || value, detail, source: '', insert: `${verb} ${value}`, current: Boolean(current) });
  let choices;
  switch (verb) {
    case '/model':
    case '/provider':
      return modelOptions(argument, option);
    case '/perms':
      choices = [option('bypass', 'YOLO: no tool approval prompts', '', shared.meta.activeMode === 'bypass'), option('ask', 'Ask before actions that need permission', '', shared.meta.activeMode === 'ask')];
      break;
    case '/effort':
      choices = runningEfforts(shared.meta).map(effort => option(effort, 'Reasoning effort', '', effort === shared.meta.effort));
      break;
    case '/login':
      choices = [...PROVIDERS.filter(({ signIn }) => signIn).map(({ name }) => name), 'cancel'].map(value => option(value, value === 'cancel' ? 'Cancel sign-in' : 'Sign in with subscription'));
      break;
    case '/resume':
      // The worker already matched the words in titles and prompts: a row a prompt matched shows that prompt.
      return (shared.meta.recent || []).filter(saved => saved && saved.id).map(saved => option(saved.id, saved.detail || '', saved.title || saved.id));
    default: {
      // A provider skill whose `argument-hint` reads `[a|b|c]` offers those words.
      const skill = catalog().find(command => (command.options || []).length && (command.name === verb || command.insert.trim() === verb));
      if (!skill) return [];
      // "nothing" first: Return on the bare name opens this list, and only a row picked here sends.
      const bare = { ...option('', `${skill.name} with no option`, 'nothing'), insert: verb };
      choices = [bare, ...skill.options.map(value => option(value, `${skill.name} ${value}`))].map(choice => ({ ...choice, run: true }));
    }
  }
  return choices.filter(choice => !argument || choice.name.toLowerCase().includes(argument) || choice.insert.toLowerCase().includes(query));
}

// Claude runs claude-opus-5-5 and lists its efforts under "opus".
function runningEfforts({ model, models = [], modelAliases = {}, modelEfforts = {} }) {
  return modelEfforts[model] || modelEfforts[models.find(id => modelAliases[id] === model)] || [];
}

function modelOptions(argument, option) {
  const args = argument.split(' ');
  const efforts = model => (shared.meta.modelEfforts || {})[model] || [];
  if (args.length === 1) {
    return PROVIDERS.filter(({ name }) => !argument || name.includes(argument)).map(({ name, label }) => option(`${name} `, `Choose ${/^[aeiou]/i.test(label) ? 'an' : 'a'} ${label} model`, label, name === provider()));
  }
  const [chosen, model, effort = ''] = args;
  if (chosen !== provider() && chosen !== 'auto') return [];
  if (args.length === 2) {
    // Claude lists its newest models only as aliases ("opus" runs claude-opus-5-5), so the row names what the alias runs.
    const aliases = shared.meta.modelAliases || {};
    const resolved = id => (aliases[id] && aliases[id] !== id ? aliases[id] : '');
    const matches = id => !model || id.toLowerCase().includes(model) || (resolved(id) && (resolved(id).toLowerCase().includes(model) || window.vcxModels.name(resolved(id)).toLowerCase().includes(model)));
    return (shared.meta.models || []).filter(matches).map(id => option(`${chosen} ${id}${efforts(id).length ? ' ' : ''}`, resolved(id) || 'Choose model', resolved(id) ? `${id} · ${window.vcxModels.name(resolved(id))}` : id, id === shared.meta.model || aliases[id] === shared.meta.model));
  }
  return efforts(model).filter(name => !effort || name.includes(effort)).map(name => option(`${chosen} ${model} ${name}`, 'Reasoning effort', name, model === shared.meta.model && name === shared.meta.effort));
}

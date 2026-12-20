'use strict';
// The providers as the page draws them, one file each (`providers/<name>.js`), in the order index.html loads them.
// What the app states of the same provider is `Facts` in vcx-config; the page keeps its own copy because it installs
// apart from the app, and vcx-shell's tests compare the two.
(() => {
  // Every key a provider states, `null` where it has none: a missing or an unknown one is refused when its file loads.
  const SHAPE = {
    // As his settings, records and commands name it.
    name: 'string', label: 'string',
    // Its logo, a file of `template/logos/` (from @lobehub/icons, MIT).
    logo: 'string',
    // The agent program it runs through (Claude Code, Codex, Antigravity), named beside its logo; none for a model
    // VCX talks to itself.
    harness: 'string?',
    // What the agents pill counts it under.
    short: 'string',
    // Its red, green and blue, kept in every debate.
    color: 'string',
    // The words of a model's name that only say who makes it.
    makers: 'object',
    // The one a nameless round or session is taken for.
    isDefault: 'boolean',
    // The one a debate's scripts name the session's own turns after, whatever runs it.
    namesOwnTurns: 'boolean',
    // Whether it runs on his own machines.
    local: 'boolean',
    // Whether its sessions report plan usage, for the Usage pill.
    usage: 'boolean',
    // The effort shown when neither he, the agent nor the model names one.
    fallbackEffort: 'string?',
    // Whether `/login` signs a subscription in to it; every other one needs no account.
    signIn: 'boolean',
    // What a token he pastes in place of a sign-in is, for its field.
    tokenHint: 'string?',
    // Whether it reports what it left running after a reply, and starts a turn when one ends.
    leavesWork: 'boolean',
    // `[command, what it does]`: the one that changes its own settings.
    settingsCommand: 'object?',
    // `(known, kit)`: its blocks of the Accounts tab beside his saved accounts, then the rows it adds to Add.
    connections: 'function',
    add: 'function',
  };
  const all = [];

  function add(provider) {
    const wrong = Object.keys(provider).filter(key => !(key in SHAPE)).concat(Object.entries(SHAPE).filter(([key, type]) =>
      !(type.endsWith('?') && provider[key] === null) && (provider[key] === null || typeof provider[key] !== type.replace('?', ''))).map(([key]) => key));
    if (wrong.length) throw new Error(`providers/${provider.name}.js: missing, mistyped or unknown: ${wrong.join(', ')}`);
    all.push(Object.freeze(provider));
  }

  const named = name => all.find(provider => provider.name === name);

  // The name of the one a session runs; its label in lower case for one this page does not know.
  function nameOf(meta) {
    const label = (meta.providerLabel || '').toLowerCase();
    return meta.provider || all.find(provider => [provider.name, provider.label.toLowerCase()].some(own => label.startsWith(own)))?.name || label;
  }

  // "Claude or Codex": the labels of those `holds` is true of.
  const anyOf = holds => all.filter(holds).map(provider => provider.label).join(' or ');

  window.vcxProviders = { all, add, named, nameOf, of: meta => named(nameOf(meta)), anyOf, default: () => all.find(provider => provider.isDefault), host: () => all.find(provider => provider.namesOwnTurns) };
})();

'use strict';
(() => {
  const NAME = 'agy';
  const LABEL = 'Antigravity';

  // A subscription, on the login agy itself keeps; none once he deleted it.
  function connections(known, { kept, fact, weekUsage, defaultModel }) {
    const own = kept(known, NAME);
    if (own.removed) return [];
    return [{ id: NAME, name: own.name || LABEL, provider: LABEL, enabled: own.enabled !== false, side: weekUsage(NAME),
      told: [fact('Account', (known[NAME] || {}).signedIn || 'Not signed in'), own.model && fact('Default model', window.vcxModels.name(own.model))].filter(Boolean),
      settings: [defaultModel({ id: NAME, provider: NAME, model: own.model })] }];
  }

  window.vcxProviders.add({
    name: NAME,
    label: LABEL,
    short: 'Agy',
    color: '133, 77, 199',
    makers: [],
    isDefault: false,
    namesOwnTurns: false,
    local: false,
    usage: false,
    fallbackEffort: null,
    signIn: false,
    tokenHint: null,
    compacts: false,
    forks: false,
    planMode: false,
    leavesWork: false,
    shortcuts: [],
    settingsCommand: null,
    connections,
    add: () => [],
  });
})();

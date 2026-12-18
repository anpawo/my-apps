'use strict';
(() => {
  const NAME = 'webchat';
  const LABEL = 'Web chat';

  // One connection: the websites the core lists, signed in through his Firefox; the model pill picks the site.
  function connections(known, { kept, fact }) {
    const own = kept(known, NAME), sites = known[NAME];
    if (own.removed || !sites) return [];
    // `rows`: the Models panel lists each site on its own row, never one vague Web chat row.
    return [{ id: NAME, name: own.name || LABEL, provider: LABEL, enabled: own.enabled !== false, side: 'No cap', rows: sites.models || [],
      told: [fact('Models', (sites.models || []).join(', ')), fact('Signed in through', 'Firefox')], settings: [] }];
  }

  window.vcxProviders.add({
    name: NAME,
    label: LABEL,
    short: 'Web',
    color: '196, 102, 46',
    makers: [],
    isDefault: false,
    namesOwnTurns: false,
    local: false,
    usage: false,
    fallbackEffort: null,
    signIn: false,
    tokenHint: null,
    leavesWork: false,
    settingsCommand: null,
    connections,
    add: () => [],
  });
})();

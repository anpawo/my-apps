'use strict';
(() => {
  const NAME = 'glm';
  const LABEL = 'GLM';

  // GLM-4.7-Flash through the free Z.ai API, its key in his Keychain: shown once the core names it.
  function connections(known, { kept, fact }) {
    const own = kept(known, NAME);
    if (own.removed || !known[NAME]) return [];
    return [{ id: NAME, name: own.name || LABEL, provider: LABEL, enabled: own.enabled !== false, side: 'Free',
      told: [fact('Model', 'GLM-4.7-Flash'), fact('Through', 'Z.ai API')], settings: [] }];
  }

  window.vcxProviders.add({
    name: NAME,
    label: LABEL,
    logo: 'logos/glm.svg',
    harness: null,
    short: 'GLM',
    color: '37, 99, 235',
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

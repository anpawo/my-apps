'use strict';
(() => {
  const NAME = 'deepseek';
  const LABEL = 'DeepSeek';

  // chat.deepseek.com in headless Firefox, signed in with his Firefox's session: shown once the core names it.
  function connections(known, { kept, fact }) {
    const own = kept(known, NAME);
    if (own.removed || !known[NAME]) return [];
    return [{ id: NAME, name: own.name || LABEL, provider: LABEL, enabled: own.enabled !== false, side: 'No cap',
      told: [fact('Signed in through', 'Firefox')], settings: [] }];
  }

  window.vcxProviders.add({
    name: NAME,
    label: LABEL,
    logo: 'logos/deepseek.svg',
    harness: null,
    short: 'DeepSeek',
    color: '77, 107, 254',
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

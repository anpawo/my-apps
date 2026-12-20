'use strict';
(() => {
  const NAME = 'qwenchat';
  const LABEL = 'Qwen';

  // chat.qwen.ai in headless Firefox, signed in with his Firefox's session: shown once the core names it.
  function connections(known, { kept, fact }) {
    const own = kept(known, NAME);
    if (own.removed || !known[NAME]) return [];
    return [{ id: NAME, name: own.name || LABEL, provider: LABEL, enabled: own.enabled !== false, side: 'No cap',
      told: [fact('Signed in through', 'Firefox')], settings: [] }];
  }

  window.vcxProviders.add({
    name: NAME,
    label: LABEL,
    logo: 'logos/qwen.svg',
    harness: null,
    short: 'Qwen',
    color: '97, 92, 237',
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

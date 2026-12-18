'use strict';
window.vcxProviders.add({
  name: 'codex',
  label: 'Codex',
  short: 'GPT',
  color: '10, 122, 102',
  makers: ['codex', 'gpt'],
  isDefault: true,
  namesOwnTurns: false,
  local: false,
  usage: true,
  fallbackEffort: null,
  signIn: true,
  tokenHint: null,
  leavesWork: false,
  settingsCommand: null,
  connections: () => [],
  add: () => [],
});

'use strict';
window.vcxProviders.add({
  name: 'claude',
  label: 'Claude',
  short: 'Claude',
  color: '199, 97, 56',
  makers: ['claude'],
  isDefault: false,
  namesOwnTurns: true,
  local: false,
  usage: true,
  fallbackEffort: null,
  signIn: true,
  tokenHint: 'What claude setup-token prints',
  leavesWork: true,
  settingsCommand: null,
  connections: () => [],
  add: () => [],
});

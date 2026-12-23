// The shortcuts: what each one's keys and name are until he changes them in Settings, what he changed, and whether a
// key press or a click is one of them. Every other script asks here, so a changed key acts at once.
(() => {
  'use strict';

  const MODIFIERS = [['ctrl', 'ctrlKey', '⌃'], ['alt', 'altKey', '⌥'], ['shift', 'shiftKey', '⇧'], ['cmd', 'metaKey', '⌘']];
  const MODIFIER_KEYS = ['Control', 'Alt', 'Shift', 'Meta'];
  const CAPS = {
    enter: '↩', tab: '⇥', escape: 'esc', arrowup: '↑', arrowdown: '↓', arrowleft: '←', arrowright: '→',
    backspace: '⌫', delete: '⌦', digits: '1–9',
  };
  // The menus' own keys reach no page: they cannot be given to anything else.
  const MENU_KEYS = ['cmd+z', 'shift+cmd+z', 'cmd+x', 'cmd+c', 'cmd+v', 'alt+shift+cmd+v', 'cmd+a', 'cmd+h', 'alt+cmd+h', 'cmd+k'];
  // `kind`: what a shortcut waits for when it is not one key press. `anywhere`: it acts whatever has the focus, so its
  // keys must hold ⌘ or ⌃. `with`: the one other shortcut its keys may also be, told apart by what is on screen.
  const GROUPS = [
    ['Textbox', [
      { id: 'send', keys: 'enter', name: 'Send the prompt' },
      { id: 'newline', keys: 'shift+enter', name: 'New line', with: 'sendNow' },
      { id: 'sendNow', keys: 'shift+enter', name: 'On an empty textbox, send the waiting prompt now', with: 'newline' },
      { id: 'recallPrevious', keys: 'arrowup', name: 'Recall the previous prompt', with: 'withdraw' },
      { id: 'withdraw', keys: 'arrowup', name: 'Withdraw the unread prompt', with: 'recallPrevious' },
      { id: 'recallNext', keys: 'arrowdown', name: 'Next prompt in history' },
      { id: 'complete', keys: 'tab', name: 'Complete a command', with: 'expandPaste' },
      { id: 'expandPaste', keys: 'tab', name: 'Expand the last paste', with: 'complete' },
      { id: 'stop', keys: 'escape', name: 'Stop the turn', with: 'close' },
      { id: 'pick', keys: 'digits', name: 'Pick an option of the open question', kind: 'digits' },
    ]],
    ['Chat', [
      { id: 'find', keys: 'cmd+f', name: 'Find in the chat', anywhere: true },
      { id: 'define', keys: 'ctrl+click', name: 'Define the word; drag to widen it', kind: 'click' },
      { id: 'gather', keys: 'ctrl', name: 'Held, select the word under the pointer', kind: 'hold' },
    ]],
    ['Window', [
      { id: 'sessions', keys: 'alt+cmd+l', name: 'Every session, in columns over the window', anywhere: true },
      { id: 'close', keys: 'escape', name: 'Close find, a preview or a panel', with: 'stop' },
      { id: 'settings', keys: 'cmd+,', name: 'Settings', anywhere: true },
      { id: 'closeWindow', keys: 'cmd+w', name: 'Close window', anywhere: true },
      { id: 'closeSession', keys: 'cmd+q', name: 'Close session', anywhere: true },
    ]],
  ];
  const rows = GROUPS.flatMap(([, group]) => group);
  const byId = new Map(rows.map(row => [row.id, row]));
  let changed = {};
  let recorder = null;

  const keysOf = id => (changed[id] && changed[id].keys) || byId.get(id).keys;
  const nameOf = id => (changed[id] && changed[id].name) || byId.get(id).name;
  const held = event => MODIFIERS.filter(([, flag]) => event[flag]).map(([name]) => name);
  const isModifier = event => MODIFIER_KEYS.includes(event.key);

  // The key's own name. Option turns a letter or a digit into another character: that key is read from its place.
  function base(event) {
    const placed = /^(?:Key([A-Z])|Digit(\d))$/.exec(event.code || '');
    if (placed && event.altKey) return (placed[1] || placed[2]).toLowerCase();
    return event.key === ' ' ? 'space' : String(event.key).toLowerCase();
  }

  const combo = (event, key = base(event)) => [...held(event), key].join('+');

  // The digit an event picks an option with, or 0. Shift is not looked at: some keyboards need it for a digit.
  function digit(event) {
    const key = /^[1-9]$/.test(event.key) ? event.key : (/^Digit([1-9])$/.exec(event.altKey ? event.code : '') || [])[1];
    const wanted = keysOf('pick').split('+').slice(0, -1).join('+');
    return key && held(event).filter(name => name !== 'shift').join('+') === wanted ? Number(key) : 0;
  }

  function is(event, id) {
    const kind = byId.get(id).kind;
    if (kind === 'digits') return digit(event) > 0;
    if (kind === 'click') return combo(event, 'click') === keysOf(id);
    if (kind === 'hold') return held(event).join('+') === keysOf(id);
    return combo(event) === keysOf(id);
  }

  const caps = keys => keys.split(/\+(?=.)/).map(part => (MODIFIERS.find(([name]) => name === part) || [])[2] || CAPS[part] || (part.length === 1 ? part.toUpperCase() : part));

  // Why `keys` cannot be the shortcut's, in a few words; empty when they can.
  function refusal(id, keys) {
    const row = byId.get(id), key = keys.split(/\+(?=.)/).pop();
    const commanded = /(?:^|\+)(?:cmd|ctrl)\+/.test(keys);
    if (!row.kind && !commanded && (row.anywhere || key.length === 1 || key === 'space')) return 'Needs ⌘ or ⌃';
    if (MENU_KEYS.includes(keys)) return 'A menu has these keys';
    const other = rows.find(other => other.id !== id && other.id !== row.with && keysOf(other.id) === keys);
    return other ? `Already: ${nameOf(other.id)}` : '';
  }

  // The keys a press or a click would give the shortcut, by its kind; null while they are not complete.
  function recorded(id, event) {
    const kind = byId.get(id).kind, modifiers = held(event);
    if (kind === 'hold') return event.type === 'keydown' && isModifier(event) ? modifiers.join('+') : null;
    if (kind === 'click') return ['click', 'contextmenu'].includes(event.type) && modifiers.length ? combo(event, 'click') : null;
    if (event.type !== 'keydown' || isModifier(event)) return null;
    if (kind === 'digits') return /^[1-9]$/.test(base(event)) || /^Digit[1-9]$/.test(event.code) ? [...modifiers.filter(name => name !== 'shift'), 'digits'].join('+') : null;
    return combo(event);
  }

  // His change goes to the app, which keeps it and tells every window; this one shows it at once. Empty keys or an
  // empty name bring the shortcut's own back.
  function change(id, { keys, name }) {
    const next = { ...changed[id] };
    if (keys !== undefined) next.keys = keys === byId.get(id).keys ? '' : keys;
    if (name !== undefined) next.name = name === byId.get(id).name ? '' : name;
    take({ ...changed, [id]: next });
    window.ipc.postMessage(JSON.stringify({ type: 'shortcut', id, keys: keys === undefined ? undefined : next.keys, name: name === undefined ? undefined : next.name }));
  }

  function take(shortcuts) {
    changed = {};
    for (const [id, value] of Object.entries(shortcuts || {})) if (byId.has(id) && value) changed[id] = { keys: String(value.keys || ''), name: String(value.name || '') };
    document.dispatchEvent(new CustomEvent('vcx:keys'));
  }

  // While the Settings sheet records a shortcut, every key and press is its own: no other script sees them.
  for (const type of ['keydown', 'keyup', 'mousedown', 'click', 'contextmenu']) {
    addEventListener(type, event => {
      if (!recorder || recorder(event) === false) return;
      event.preventDefault();
      event.stopImmediatePropagation();
    }, true);
  }

  window.vcxKeys = {
    is, digit, isModifier, combo, caps, refusal, recorded, change, take,
    record: handler => { recorder = handler; },
    get groups() { return GROUPS.map(([title, group]) => [title, group.map(row => ({ id: row.id, kind: row.kind || 'key', keys: keysOf(row.id), name: nameOf(row.id) }))]); },
  };
})();

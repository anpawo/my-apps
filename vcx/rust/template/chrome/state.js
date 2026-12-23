// What the parts of the chrome share: the session as last told, and what is drawn of it.

export const COMPACT_TOKENS = new Intl.NumberFormat('en-US', { notation: 'compact' });
export const COLORS = {
  directory: 'rgb(71 92 179)', model: 'rgb(173 46 115)', mode: 'rgb(191 38 38)', tokens: 'rgb(33 99 171)',
  pullRequest: 'rgb(107 64 179)', ready: 'rgb(26 115 46)', agents: 'rgb(10, 122, 102)', uncommitted: 'rgb(173 46 97)', unpushed: 'rgb(140 92 20)', plain: 'rgb(0 0 0 / 0.6)',
};
// What the session loaded, in this order, and what each card is called.
export const CAPABILITIES = [['Hooks', 'HOOKS', 'link'], ['Skills', 'SKILLS', 'sparkles'], ['Commands', 'COMMANDS', 'command'], ['MCP', 'MCP', 'server'],
  ['Instructions', 'MD Files', 'file'], ['RAG', 'RAG', 'brain']];
export const REDUCED_MOTION_MS = 100;
// The Settings sheet's panels, under the side bar's group titles.
export const CAPABILITY_TITLES = CAPABILITIES.map(([title]) => title);
export const SETTINGS_LABELS = { Instructions: 'MD Files' };
// What a settings click changed is read back once the worker has written it.
export const READ_BACK_MS = 400;
export const NO_FIGURE = '–';
// The used share that starts a quota line's week (`32% - reset Thu 18h00`); a dash or a problem has none.
export const WEEK_USED = /^(\d+)%/;
export const state = { meta: {}, rows: new Map(), order: [], progress: null, update: null, tasks: null, quota: null, machine: null, settings: null, login: null };
export const sheet = { open: false, signature: '', tab: null, choose: null, pendingOrder: null, adding: false, editing: null, ask: null, motions: null };
// The shortcut picked in the Keys panel, which of its two halves is being changed ('keys' or 'name'), and why the
// keys just pressed were refused.
export const keysPanel = { picked: null, editing: null, said: '' };
export const shown = { chips: new Map(), separators: new Map(), kinds: null, rounds: 0, tasks: '', taskPlaces: '', title: '', status: '', request: '' };

// What more than one of these files writes.
export const shared = {
  popover: null,
  answering: null,
  clock: () => Date.now(),
};

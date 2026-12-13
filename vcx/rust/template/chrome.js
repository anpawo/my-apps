'use strict';
// The window around the transcript and the composer, as the Swift `VCXView` draws it: the status line, the status bar
// and its popovers, the permission prompt, the task bar, notices and the title. It reads the messages app.js reads.
// Each element is one of his web templates (~/self/templates/web), named where its effect is copied.
(() => {
  // Swift `ProgressChip` and `UpdateChip` cut their words past this many characters.
  const LONGEST_CHIP_WORDS = 40;
  const ELAPSED_TICK_MS = 1000;
  const SECONDS_PER_MINUTE = 60;
  const SECONDS_PER_HOUR = 3600;
  const THOUSAND = 1000;
  const COMPACT_TOKENS = new Intl.NumberFormat('en-US', { notation: 'compact' });
  const WEEKLY_RESET = /(% wk) - (reset .+?)(?= - |$)/;
  const POPOVER_GAP_PX = 6;
  const DIALOG_POP_MS = 100;
  const NOTICE_SPRING = { duration: 350, easing: 'cubic-bezier(.2, .9, .25, 1)' };
  const TITLE_MIN_PX = 12;
  // Qwen and agy report no plan usage, so the bar shows no Usage chip for them.
  const UNMETERED = ['qwen', 'agy'];
  // Swift `statusBar`: the update comes in from the left, the pull request from the right.
  const CHIP_SIDES = { update: -1, pullRequest: 1, agents: 1 };
  const AGENT_LABELS = { claude: 'Claude', codex: 'GPT', agy: 'Agy', qwen: 'Qwen' };
  const CHIP_SLIDE_MS = 280;
  // Swift `HoverPress`: a press pulls a button's edges in by this much, never under this scale.
  const PRESS_SHRINK_PX = 6;
  const PRESS_SCALE_MIN = 0.94;
  const UPDATE_BUBBLE_GAP_PX = 6;
  const TASK_STATES = { working: 'working', ready: 'ready', waiting: 'waiting for you', failed: 'needs attention', pending: 'background agents running', fresh: 'new',
    detached: 'window closed, still running' };
  // The status pill's own fills (WT-037): violet, orange, grey and green.
  const TONE_FILLS = { busy: '#b4a5e7', pending: '#e28e4f', off: '#afb2b7', ready: '#88cb9e' };
  const COLORS = {
    directory: 'rgb(71 92 179)', model: 'rgb(173 46 115)', mode: 'rgb(191 38 38)', tokens: 'rgb(33 99 171)',
    pullRequest: 'rgb(107 64 179)', ready: 'rgb(26 115 46)', uncommitted: 'rgb(173 46 97)', unpushed: 'rgb(140 92 20)', plain: 'rgb(0 0 0 / 0.6)',
  };
  // Fleet's session tints (Swift `SessionState.tint`); fresh has no hue there, grey on this white panel.
  const TASK_COLORS = { working: 'rgb(255 89 82)', ready: 'rgb(61 209 89)', waiting: 'rgb(69 158 255)', failed: 'rgb(255 158 38)', pending: 'rgb(179 122 255)',
    fresh: 'rgb(150 150 150)', detached: 'rgb(150 150 150)' };
  // Swift `sessionPanel`: what the session loaded, in this order, and what each card is called.
  const CAPABILITIES = [['Hooks', 'HOOKS', 'link'], ['Skills', 'SKILLS', 'sparkles'], ['Commands', 'COMMANDS', 'command'], ['MCP', 'MCP', 'server'],
    ['Instructions', 'MD Files', 'file'], ['RAG', 'RAG', 'brain']];
  // The sheet zooms in from 108 % and unblurs (template 22, "Zooms in from 108% and unblurs"), on a slow-start curve
  // so its fade shows from the start; it goes faster, speeding up.
  const ZOOM_IN_MS = 400;
  const ZOOM_OUT_MS = 250;
  const ZOOM_FROM = 1.08;
  const ZOOM_BLUR_PX = 8;
  const ZOOM_IN_EASING = 'cubic-bezier(.4, 0, .2, 1)';
  const ZOOM_OUT_EASING = 'cubic-bezier(.4, 0, 1, 1)';
  const REDUCED_MOTION_MS = 100;
  const ICONS = {
    // The recon dashboard's gear (lucide `Settings`).
    settings: '<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/>',
    copy: '<rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>',
    check: '<path d="M20 6 9 17l-5-5"/>',
    search: '<circle cx="11" cy="11" r="8"/><path d="m21 21-4.3-4.3"/>',
    close: '<path d="M18 6 6 18M6 6l12 12"/>',
    warning: '<circle cx="12" cy="12" r="9"/><path d="M12 7v6m0 4h.01"/>',
    retry: '<path d="M3 11a9 9 0 1 1 2.5 7M3 4v7h7"/>',
    link: '<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>',
    sparkles: '<path d="M9.94 15.5A2 2 0 0 0 8.5 14.06l-6.13-1.58a.5.5 0 0 1 0-.96L8.5 9.94A2 2 0 0 0 9.94 8.5l1.58-6.13a.5.5 0 0 1 .96 0L14.06 8.5A2 2 0 0 0 15.5 9.94l6.13 1.58a.5.5 0 0 1 0 .96L15.5 14.06a2 2 0 0 0-1.44 1.44l-1.58 6.13a.5.5 0 0 1-.96 0z"/><path d="M20 3v4M22 5h-4M4 17v2M5 18H3"/>',
    command: '<path d="M15 6v12a3 3 0 1 0 3-3H6a3 3 0 1 0 3 3V6a3 3 0 1 0-3 3h12a3 3 0 1 0-3-3"/>',
    server: '<rect width="20" height="8" x="2" y="2" rx="2"/><rect width="20" height="8" x="2" y="14" rx="2"/><path d="M6 6h.01M6 18h.01"/>',
    file: '<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4M10 9H8M16 13H8M16 17H8"/>',
    terminal: '<path d="m4 17 6-6-6-6M12 19h8"/>',
    user: '<path d="M19 21v-2a4 4 0 0 0-4-4H9a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>',
    cpu: '<rect width="16" height="16" x="4" y="4" rx="2"/><rect width="6" height="6" x="9" y="9" rx="1"/><path d="M15 2v2M15 20v2M2 15h2M2 9h2M20 15h2M20 9h2M9 2v2M9 20v2"/>',
    activity: '<path d="M22 12h-4l-3 9L9 3l-3 9H2"/>',
    order: '<path d="m3 16 4 4 4-4M7 20V4M21 8l-4-4-4 4M17 4v16"/>',
    grip: '<circle cx="9" cy="5" r="1.6"/><circle cx="9" cy="12" r="1.6"/><circle cx="9" cy="19" r="1.6"/><circle cx="15" cy="5" r="1.6"/><circle cx="15" cy="12" r="1.6"/><circle cx="15" cy="19" r="1.6"/>',
    keyboard: '<rect width="20" height="16" x="2" y="4" rx="2"/><path d="M6 8h.01M10 8h.01M14 8h.01M18 8h.01M8 12h.01M12 12h.01M16 12h.01M7 16h10"/>',
    brain: '<path d="M12 5a3 3 0 1 0-5.997.125 4 4 0 0 0-2.526 5.77 4 4 0 0 0 .556 6.588A4 4 0 1 0 12 18Z"/><path d="M12 5a3 3 0 1 1 5.997.125 4 4 0 0 1 2.526 5.77 4 4 0 0 1-.556 6.588A4 4 0 1 1 12 18Z"/><path d="M15 13a4.5 4.5 0 0 1-3-4 4.5 4.5 0 0 1-3 4"/>',
  };
  // An ERRORS line starts with its date, then a colon or a dash (Swift `capabilityItems`).
  const RULE_DATE = /^[0-9/, -]+?(: | \u2014 )/;
  // The Settings sheet's panels, under the side bar's group titles.
  const CAPABILITY_TITLES = CAPABILITIES.map(([title]) => title);
  const SETTINGS_GROUPS = [['This window', ['Session']], ['Agents', ['Accounts', 'Fallback']], ['VCX', ['Background', 'Keys']], ['Loaded', CAPABILITY_TITLES]];
  const SETTINGS_TABS = SETTINGS_GROUPS.flatMap(([, names]) => names);
  const SETTINGS_GLYPHS = { Session: 'terminal', Accounts: 'user', Fallback: 'order', Background: 'activity', Keys: 'keyboard',
    ...Object.fromEntries(CAPABILITIES.map(([title, , glyph]) => [title, glyph])) };
  const SETTINGS_LABELS = { Instructions: 'MD Files' };
  // What a settings click changed is read back once the worker has written it.
  const READ_BACK_MS = 400;
  const QWEN_HOSTS = { pc: 'Windows PC' };
  // The providers `/login` signs a subscription in to; every other one is a local model or needs no account.
  const SIGN_IN_PROVIDERS = ['claude', 'codex'];
  // The connections VCX comes with, by id: deleted, each is brought back from Add.
  const BUILT_IN = { qwen: 'Qwen', agy: 'Antigravity' };
  // Swift `SettingsPopup`'s own figure: the conversation a new turn is handed.
  const RECENT_KB = 48;
  const MS_PER_SECOND = 1000;
  // Where a quota line's week names its reset, told by the pill's tooltip: `32% - reset Thu 18h00`.
  const QUOTA_RESET = / - (reset .+)$/;
  // A web line counts the day's prompts instead: `1/25 today - reset 00h00`.
  const WEB_USED = /^(\d+)\/(\d+)/;
  const NO_FIGURE = '–';
  // The used share that starts a quota line's week (`32% - reset Thu 18h00`); a dash or a problem has none.
  const WEEK_USED = /^(\d+)%/;
  // The status bar's pills the Session tab tells, under the names the sheet gives them.
  const PILL_NAMES = { model: 'Model', directory: 'Directory', mode: 'Mode', agents: 'Agents', tokens: 'Context', usage: 'Usage', repo: 'Repository', pullRequest: 'Pull request' };
  // A block's height easing from what it tells to what he can change, as the settings box's panes do.
  const BLOCK_SWAP_MS = 200;
  const ASK_POP_MS = 100;
  const ASK_GAP_PX = 4;
  const ASK_RISE_PX = 8;
  // What the Keys panel says on a group's band: what the picked shortcut waits for.
  const KEYS_HINTS = { picked: 'Click its keys or its name', keys: 'Press the new keys, \u232b for its own', click: 'Click here with the new keys held', name: 'Return keeps it, empty for its own' };

  const $ = id => document.getElementById(id);
  const post = message => window.ipc.postMessage(JSON.stringify(message));
  const state = { meta: {}, rows: new Map(), order: [], progress: null, update: null, tasks: null, quota: null, settings: null, login: null };
  const sheet = { open: false, signature: '', tab: null, choose: null, pendingOrder: null, adding: false, editing: null, ask: null, motions: null };
  // The shortcut picked in the Keys panel, which of its two halves is being changed ('keys' or 'name'), and why the
  // keys just pressed were refused.
  const keysPanel = { picked: null, editing: null, said: '' };
  let keyAt = -Infinity, forwardOnly = false;
  const shown = { chips: new Map(), separators: new Map(), kinds: null, rounds: 0, tasks: '', taskPlaces: '', title: '', status: '', request: '' };
  let popover = null;
  // The provider whose models the model picker lists; the session switches only once one of them is picked.
  let previewed = null;
  let busySince = null;
  let ticking = null;
  let answering = null;
  let clock = () => Date.now();

  function make(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function button(className, text, action) {
    const node = make('button', className, text);
    node.type = 'button';
    node.addEventListener('click', event => {
      event.stopPropagation();
      action(event);
    });
    return node;
  }

  // ---- Effect: status pill (WT-037) ----
  // Gives a pill a new word and fill: the word fades out, swaps and fades in while the pill eases to its new width.
  async function setPill(pill, word, fill, dur = 300) {
    const from = pill.offsetWidth;
    pill.classList.add('swap');
    await new Promise(r => setTimeout(r, dur / 2));
    pill.querySelector('span').textContent = word;
    pill.style.setProperty('--fill', fill);
    const to = pill.offsetWidth;
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) pill.animate([{ width: from + 'px' }, { width: to + 'px' }], { duration: dur, easing: 'ease-out' });
    pill.classList.remove('swap');
  }
  // ---- End of effect ----

  // ---- Effect: progress bar (WT-104) ----
  function progress(el, value) {
    el.style.setProperty('--value', value);
    el.ariaValueNow = value;
  }
  // ---- End of effect ----

  // ---- Effect: dialog with a sticky title bar and a footer bar (WT-072) ----
  // Holds `title` (the bar's <p>) on one line: back to its CSS size, then as much smaller as its line asks, `min` px
  // at least, at every change of its size.
  function oneLine(title, { min = 18 } = {}) {
    const fit = () => {
      title.style.fontSize = '';
      const size = parseFloat(getComputedStyle(title).fontSize);
      if (title.scrollWidth > title.clientWidth) title.style.fontSize = `${Math.max(min, Math.floor(size * title.clientWidth / title.scrollWidth * 10) / 10)}px`;
    };
    new ResizeObserver(fit).observe(title);
    return fit;
  }
  // ---- End of effect ----

  // ---- Effect: table from data rows (WT-085) ----
  // rows: [{column: value, tone?}]; set(rows) redraws the table.
  function table(el) {
    const make = (tag, props) => Object.assign(document.createElement(tag), props);
    return rows => {
      const cols = Object.keys(rows[0] || {}).filter(k => k !== 'tone');
      const num = cols.map(c => rows.some(r => typeof r[c] === 'number') && rows.every(r => r[c] == null || typeof r[c] === 'number'));
      const places = cols.map((c, i) => num[i] ? Math.max(0, ...rows.map(r => Math.min(2, (String(r[c] ?? '').split('.')[1] || '').length))) : 0);
      const text = (v, i) => num[i] && typeof v === 'number' ? v.toLocaleString('en-US', { minimumFractionDigits: places[i], maximumFractionDigits: places[i] }) : v ?? '';
      const tr = (tag, values, tone) => {
        const row = make('tr', { className: tone ? 't-' + tone : '' });
        row.append(...values.map((v, i) => make(tag, { className: num[i] ? 'num' : '', textContent: tag === 'th' ? v : text(v, i) })));
        return row;
      };
      el.tHead.replaceChildren(tr('th', cols));
      el.tBodies[0].replaceChildren(...rows.map(r => tr('td', cols.map(c => r[c]), r.tone)));
    };
  }
  // ---- End of effect ----

  // ---- Effect: side bar of count cards (WT-050) ----
  // bar: the panel; onChoose(card) is told each card clicked. A card's number is its data-count. On the first draw each
  // number counts up from 0 (a second, half the way in its first fifth), rising out of its box from 95 % of its size.
  // A click marks the card as chosen. A
  // card, title or warning added to or taken from the bar fades in or out, the others move to their new place, and
  // the bar's height follows, clipped to it. Returns choose(card), to choose one from code.
  function cardBar(bar, { slide = 300, count = 1000, onChoose } = {}) {
    const how = { duration: slide, easing: 'cubic-bezier(.16, 1, .3, 1)' };
    const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
    const number = card => {
      const n = card.dataset.count;
      if (n === undefined || card.querySelector('.num')) return;
      const box = document.createElement('span'), digits = document.createElement('span');
      box.className = 'num'; box.style.minWidth = `${n.length}ch`; box.append(digits); digits.textContent = n;
      card.querySelector('.name').before(box);
      // room after the name for a second digit: the bar keeps its width from 9 to 10
      card.querySelector('.name').style.paddingRight = `${Math.max(0, 2 - n.length)}ch`;
      return [digits, Number(n)];
    };
    const counting = [...bar.querySelectorAll('.card')].map(number).filter(Boolean);
    if (!still()) {
      const start = performance.now();
      requestAnimationFrame(function step(now) {
        const t = Math.min(1, Math.max(0, (now - start) / count)), k = 1 - (1 - t) ** 4;
        for (const [el, to] of counting) { el.textContent = Math.round(to * k); el.style.scale = .95 + .05 * k; el.style.translate = `0 ${.3 * (1 - k)}em`; }
        if (t < 1) requestAnimationFrame(step);
      });
    }

    // The glass, for a bar whose cards carry one (the Settings sheet's): where the outline opens, from the top of
    // its upper curve to the foot of its lower one; a click slides it from the card that had it.
    const opening = (card, glass) => {
      const top = bar.clientTop + card.offsetTop + card.clientTop + glass.offsetTop - 12;
      return [top, top + glass.offsetHeight + 24];
    };
    const open = () => {
      const card = bar.querySelector('.card[aria-current]'), glass = card?.querySelector('.card-glass');
      const [a, b] = glass ? opening(card, glass) : [0, 0];
      bar.style.setProperty('--cut-a', `${a}px`); bar.style.setProperty('--cut-b', `${b}px`);
    };
    if (bar.querySelector('.card-glass')) new ResizeObserver(open).observe(bar);
    const choose = card => {
      const was = bar.querySelector('.card[aria-current]');
      if (was === card) return;
      was?.removeAttribute('aria-current');
      card.setAttribute('aria-current', 'true');
      const glass = card.querySelector('.card-glass');
      if (!glass) return;
      open();
      const d = was ? was.getBoundingClientRect().top - card.getBoundingClientRect().top : 0;
      if (!d || still() || !bar.offsetParent) return;
      const [a, b] = opening(card, glass);
      card.style.zIndex = 1;
      glass.animate([{ transform: `translateY(${d}px)` }, { transform: 'none' }], how).finished.finally(() => { card.style.zIndex = ''; });
      bar.animate([{ '--cut-a': `${a + d}px`, '--cut-b': `${b + d}px` }, { '--cut-a': `${a}px`, '--cut-b': `${b}px` }], how);
    };
    bar.addEventListener('click', e => {
      const card = e.target.closest('.card');
      if (card && !card.disabled) { choose(card); onChoose?.(card); }
    });

    // what comes and goes: items known by their tag and their name
    const read = () => new Map([...bar.querySelectorAll('h2, .card, [role=alert]')].filter(e => !e.dataset.ghost)
      .map(e => [`${e.tagName}:${e.dataset.card ?? e.textContent}`, { el: e, top: e.offsetTop, left: e.offsetLeft, width: e.offsetWidth }]));
    let at = read(), tall = bar.offsetHeight, grow;
    new MutationObserver(changes => {
      if (!changes.some(c => [...c.addedNodes, ...c.removedNodes].some(n => n instanceof HTMLElement && !n.dataset.ghost))) return;
      for (const card of bar.querySelectorAll('.card')) number(card);
      // A hidden page (a window behind another) draws no frames, so its motions would wait and play once it shows.
      const now = read(), unseen = document.hidden, calm = still() || unseen;
      for (const [k, was] of at) {
        const e = was.el;
        if (unseen || now.has(k) || (e.isConnected && bar.contains(e))) continue;
        e.dataset.ghost = '1'; e.inert = true;
        Object.assign(e.style, { position: 'absolute', top: `${was.top}px`, left: `${was.left}px`, width: `${was.width}px`, margin: '0', pointerEvents: 'none' });
        bar.append(e);
        e.animate([{ opacity: 1 }, { opacity: 0 }], { ...how, duration: slide * 2 / 3, fill: 'forwards' }).finished.finally(() => e.remove());
      }
      for (const [k, is] of now) {
        const was = at.get(k);
        if (!was && !unseen) is.el.animate([{ opacity: 0, transform: 'scale(.97)' }, { opacity: 1, transform: 'none' }], how);
        else if (!calm && was.top !== is.top) is.el.animate([{ transform: `translateY(${was.top - is.top}px)` }, { transform: 'none' }], { ...how, composite: 'add' });
      }
      const from = grow?.playState === 'running' ? bar.offsetHeight : tall;
      grow?.cancel();
      at = now; tall = bar.offsetHeight;
      if (calm || from === tall) return;
      Object.assign(bar.style, { overflow: 'clip', overflowClipMargin: '1px' });
      grow = bar.animate([{ height: `${from}px` }, { height: `${tall}px` }], how);
      grow.finished.then(() => Object.assign(bar.style, { overflow: '', overflowClipMargin: '' }), () => {});
    }).observe(bar, { childList: true, subtree: true });
    return choose;
  }
  // ---- End of effect ----

  // ---- Effect: search field and filter button with value lists (WT-030) ----
  // The search lets through the rows whose text holds what is typed. A click on the button opens the lists under it,
  // centred on it: a block per list, its name on a grey band over its values, each with a checkbox and the count of
  // rows holding it, the most first. In a list any value ticked lets a row through, none ticked all of them; the lists
  // narrow each other and the search. While values are ticked the button turns blue and says how many, the number
  // sliding in from no width; the lists stay open while values are ticked, and Escape, the button or a pointerdown
  // outside closes them. `at`: the button's
  // wrapper, or null for the search alone; `lists`: [[name, row => its value]]; `text(row)`: what the search reads;
  // `show(row, on)` shows or hides a row; `reset`, if given, clears the search and the ticks and is disabled while
  // there are none.
  function tableFilter({ find, at, rows, lists = [], text, show, reset }) {
    const input = find.querySelector('input'), btn = at?.querySelector('.lists-btn'), box = at?.querySelector('.lists');
    const ticked = Object.fromEntries(lists.map(([l]) => [l, new Set()]));
    const query = () => input.value.trim().toLowerCase();
    const fits = r => (!query() || text(r).toLowerCase().includes(query())) && lists.every(([l, of]) => !ticked[l].size || ticked[l].has(of(r)));
    const open = on => { box.hidden = !on; btn.ariaExpanded = on; };
    const draw = () => box.replaceChildren(...lists.map(([l, of]) => {
      const count = new Map();
      for (const r of rows) count.set(of(r), (count.get(of(r)) ?? 0) + 1);
      const block = document.createElement('div'), name = document.createElement('p'), values = document.createElement('div');
      block.className = 'list'; block.role = 'group'; block.ariaLabel = l; name.textContent = l;
      values.append(...[...count].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([v, n]) => {
        const label = document.createElement('label'), tick = document.createElement('input'), word = document.createElement('span'), k = document.createElement('small');
        tick.type = 'checkbox'; tick.checked = ticked[l].has(v);
        tick.onchange = () => { ticked[l].has(v) ? ticked[l].delete(v) : ticked[l].add(v); refresh(false); };
        word.textContent = v; k.textContent = n;
        label.append(tick, word, k);
        return label;
      }));
      block.append(name, values);
      return block;
    }));
    // a tick leaves the lists open and drawn as they are, so a scrolled list keeps its place
  const refresh = (redraw = true) => {
      const n = Object.values(ticked).reduce((n, s) => n + s.size, 0);
      if (reset) reset.disabled = !n && !query();
      for (const r of rows) show(r, fits(r));
      if (!at) return;
      btn.classList.toggle('chosen', n > 0);
      if (n) btn.querySelector('.count span').textContent = n; // closing, it keeps the last number, not a 0
      if (redraw) draw();
    };
    input.addEventListener('input', refresh);
    if (reset) reset.onclick = () => { input.value = ''; Object.values(ticked).forEach(s => s.clear()); refresh(); };
    if (at) {
      btn.onclick = () => open(box.hidden);
      addEventListener('pointerdown', e => !box.hidden && !at.contains(e.target) && open(false));
      addEventListener('keydown', e => window.vcxKeys.is(e, 'close') && !box.hidden && open(false));
    }
    refresh();
  }
  // ---- End of effect ----

  // ---- Effect: copy to checkmark (WT-020); the page has no clipboard of its own, so the core writes it ----
  // A click on button copies `text`; its copy icon turns into a check and its label into the copied one for `show` ms.
  // button holds the two labels (`b`, the second hidden) and the two icons (`.go`, the second, the check, hidden).
  function copyCheck(button, text, { show = 1500 } = {}) {
    // the svgs have no hidden property, so the attribute is toggled
    const [label, done, icon, tick] = button.querySelectorAll('b, .go');
    // the old pair fades out, then the new one fades in where it was
    const fade = (els, opacity) => Promise.all(els.map(el => el.animate({ opacity }, { duration: 120, easing: 'ease-out' }).finished));
    const copied = async on => {
      await fade(on ? [label, icon] : [done, tick], [1, 0]);
      for (const el of [label, icon]) el.toggleAttribute('hidden', on);
      for (const el of [done, tick]) el.toggleAttribute('hidden', !on);
      fade(on ? [done, tick] : [label, icon], [0, 1]);
    };
    button.addEventListener('click', () => Promise.resolve(post({ type: 'copy', text: typeof text === 'function' ? text() : text })).then(() => {
      copied(true);
      setTimeout(() => copied(false), show);
    }));
  }
  // ---- End of effect ----

  // The elements index.html does not carry: placed once, beside the ones app.js keeps drawing until it lets go of them.
  function place() {
    const status = $('status');
    const pill = make('span', 'pill');
    pill.id = 'status-pill';
    const word = $('status-text');
    word.replaceWith(pill);
    pill.append(word);
    const doing = make('span');
    doing.id = 'status-doing';
    const elapsedNode = make('span');
    elapsedNode.id = 'status-elapsed';
    const actions = make('span');
    actions.id = 'status-actions';
    status.append(elapsedNode, actions, doing);
    const note = make('p');
    note.id = 'status-note';
    note.hidden = true;
    const permission = make('section', 'dialog light');
    permission.id = 'permission';
    permission.hidden = true;
    status.before(permission);
    status.before(loginPanel());
    status.after(note);
    const tasks = make('section');
    tasks.id = 'tasks';
    const header = make('header');
    header.append(make('span', 'name', 'SESSIONS'), make('span', 'count'));
    const bar = make('div', 'bar');
    tasks.append(header, bar);
    // The card stays marked as this window's own: the window the click brings up marks its card, and a mark moved
    // here would still be on the other card once he comes back, so his next click on this one changed nothing.
    cardBar(bar, { onChoose: card => {
      post({ type: 'focus', id: card.dataset.id, scroll: tasks.scrollTop });
      shown.tasks = '';
      drawTasks();
    } });
    // The page scrolls the bar itself: scrolled by WebKit's compositor, it was seen drawn a row away from where its
    // cards answered the pointer.
    tasks.addEventListener('wheel', event => { tasks.scrollTop += event.deltaY; }, { passive: true });
    const layer = make('div', 'pop');
    layer.id = 'popover';
    layer.hidden = true;
    const words = make('p');
    words.id = 'update-words';
    words.ariaHidden = 'true';
    const veil = make('div');
    veil.id = 'settings-veil';
    veil.hidden = true;
    const ask = make('div');
    ask.id = 'settings-ask';
    ask.role = 'alertdialog';
    ask.hidden = true;
    document.body.append(sessionPanel(tasks), layer, veil, settingsSheet(), ask, words);
  }

  function icon(name, className = 'go') {
    return `<svg class="${className}" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`;
  }

  // The left side: every window's task, then Settings as the composer's box, which opens the Settings sheet.
  function sessionPanel(tasks) {
    const panel = make('aside');
    panel.id = 'session';
    const box = button('b b-outline wide', '', () => openSettings());
    box.id = 'settings-box';
    box.innerHTML = `${icon('settings')}<b>SETTINGS</b>`;
    panel.append(tasks, box);
    return panel;
  }

  // Antigravity's commands name it agy, as the composer's `provider`.
  function provider(meta) {
    const label = meta.provider || (meta.providerLabel || '').toLowerCase();
    return label.startsWith('antigravity') ? 'agy' : label;
  }

  function effectiveEffort(meta) {
    return meta.effort || meta.defaultEffort || (meta.modelDefaultEfforts || {})[meta.model] || (provider(meta) === 'qwen' ? 'off' : null);
  }

  // Until the provider reports its model, the effort read from settings may belong to another model.
  function modelLoading(meta) {
    return meta.ready === true && meta.model === meta.providerLabel;
  }

  function modelStatus(meta) {
    if (modelLoading(meta)) return 'Loading…';
    const effort = effectiveEffort(meta);
    return window.vcxModels.own(meta) + (effort ? ` - ${effort}` : '');
  }

  // Swift `Session.directoryLabel`: the repository's name, else the folder under ~/self as outer/last, else ~-relative.
  function directoryLabel(meta) {
    if (meta.repositoryDirectory) return meta.repositoryDirectory;
    const cwd = meta.cwd || '';
    const inSelf = cwd.match(/^\/Users\/[^/]+\/self\/(.+)$/);
    if (inSelf) {
      const parts = inSelf[1].split('/').filter(Boolean);
      return parts.length > 2 ? `${parts[0]}/${parts.at(-1)}` : parts.join('/');
    }
    const home = cwd.match(/^\/Users\/[^/]+(\/.*)?$/);
    return home ? `~${home[1] || ''}` : cwd;
  }

  function contextChip(meta) {
    const used = COMPACT_TOKENS.format(meta.contextUsed || 0);
    return { kind: 'tokens', color: COLORS.tokens, text: `${used} tokens` };
  }

  function repositoryLabel(meta) {
    return `@${meta.branch}${meta.repositoryStatus ? ` - ${meta.repositoryStatus}` : ''}`;
  }

  function repositoryColor(meta) {
    return { uncommitted: COLORS.uncommitted, unpushed: COLORS.unpushed, 'up to date': COLORS.ready }[meta.repositoryStatus] || COLORS.plain;
  }

  function showsUsage(meta) {
    return !UNMETERED.includes(provider(meta)) && !!meta.usage;
  }

  function usageChip(meta) {
    const usage = meta.usage;
    return { kind: 'usage', text: usage.replace(WEEKLY_RESET, '$1'), title: usage.match(WEEKLY_RESET)?.[2], color: usageColor(meta) };
  }

  // Green at no usage, through amber, to red at the whole plan, as the Swift chip's hue.
  function usageColor(meta) {
    return typeof meta.usagePercent === 'number' ? usageHue(meta.usagePercent) : COLORS.plain;
  }

  function usageHue(percent) {
    const hue = (1 - Math.min(100, Math.max(0, percent)) / 100) / 3;
    return hsb(hue, 0.85, 0.45);
  }

  function hsb(hue, saturation, brightness) {
    const channel = n => {
      const k = (n + hue * 6) % 6;
      return Math.round(255 * (brightness - brightness * saturation * Math.max(0, Math.min(k, 4 - k, 1))));
    };
    return `rgb(${channel(5)} ${channel(3)} ${channel(1)})`;
  }

  // Swift `Session.activityLabel`.
  function activity(meta) {
    if (meta.busy) return meta.status === 'Reconnecting…' ? meta.status : 'Thinking';
    if (!meta.ready) return 'Not connected';
    if (meta.needsAttention || meta.status === 'Stopped') return meta.status;
    return meta.backgroundTasks > 0 ? 'Pending action' : 'Ready';
  }

  function firstLine(html) {
    const parsed = document.createElement('template');
    parsed.innerHTML = html;
    const block = [...parsed.content.children].find(node => node.textContent.trim());
    return block ? block.textContent.trim().split('\n')[0].trim() : '';
  }

  function doing() {
    for (const row of window.vcx.turnRows) {
      if (row.kind !== 'assistant') continue;
      if (row.items.some(item => item.finalAnswer)) return '';
      const line = firstLine(row.items.map(item => item.html || '').join(''));
      if (line) return line;
    }
    return '';
  }

  // The actions this turn has run so far, as its work block counts them.
  function actionCount() {
    let count = 0;
    for (const row of window.vcx.turnRows) if (row.kind === 'activity') count += row.items.length;
    return count;
  }

  function elapsed() {
    if (busySince === null) return '';
    const seconds = Math.max(0, Math.floor((clock() - busySince) / THOUSAND));
    const minutes = Math.floor((seconds % SECONDS_PER_HOUR) / SECONDS_PER_MINUTE), rest = String(seconds % SECONDS_PER_MINUTE).padStart(2, '0');
    return seconds >= SECONDS_PER_HOUR ? `${Math.floor(seconds / SECONDS_PER_HOUR)}:${String(minutes).padStart(2, '0')}:${rest}` : `${minutes}:${rest}`;
  }

  function drawProgress(ready, timer) {
    const current = $('status-progress');
    if (!state.progress) return current?.remove();
    const { label, detail, fraction } = state.progress;
    const chip = current || newChip({ kind: 'progress', glide: true });
    chip.id = 'status-progress';
    chip.dataset.chip = 'progress';
    drawGlide(chip, cut(label), timer ? '' : detail, fraction || 0);
    const anchor = ready ? $('status-elapsed') : $('status');
    if (anchor.nextElementSibling !== chip) {
      anchor.after(chip);
      slide(chip, 0, true);
    }
  }

  function drawStatus() {
    const meta = state.meta;
    const pending = !meta.busy && !meta.needsAttention && meta.backgroundTasks > 0;
    const tone = meta.busy ? 'busy' : !meta.ready ? 'off' : pending ? 'pending' : 'ready';
    $('dot').className = tone;
    $('status').dataset.tone = tone;
    const pill = $('status-pill'), word = activity(meta) || '';
    // app.js still writes its own word on each state; ours goes back at once unless it changed, then it swaps in.
    if (shown.status && word !== shown.status) setPill(pill, word, TONE_FILLS[tone]);
    else {
      $('status-text').textContent = word;
      pill.style.setProperty('--fill', TONE_FILLS[tone]);
    }
    shown.status = word;
    const running = meta.busy ? doing() : '';
    $('status-doing').textContent = running ? `· ${running}` : '';
    const ready = word === 'Ready', detail = state.progress?.detail || '';
    const timer = ready && /^(?:[\d.]+ (?:s|min|h) left|any moment)$/.test(detail) ? detail : '';
    const time = meta.busy ? elapsed() : timer;
    $('status-elapsed').textContent = time ? `· ${time}` : '';
    drawProgress(ready, timer);
    const actions = meta.busy ? actionCount() : 0;
    $('status-actions').textContent = actions ? `· ${actions} ${actions === 1 ? 'action' : 'actions'}` : '';
    const requests = meta.requests || [];
    const asking = requests.length > 0 && requests[0].kind !== 'question';
    const note = asking ? 'Your answer is needed' : !meta.ready && meta.status ? meta.status : '';
    $('status-note').textContent = note;
    $('status-note').hidden = !note;
  }

  // The clock runs only while a turn does; hidden windows keep their timers, they only lose frames.
  function tick() {
    if (state.meta.busy && busySince === null) busySince = clock();
    if (!state.meta.busy) busySince = null;
    if (state.meta.busy && !ticking) ticking = setInterval(drawStatus, ELAPSED_TICK_MS);
    if (!state.meta.busy && ticking) {
      clearInterval(ticking);
      ticking = null;
    }
  }

  // The turns the other models took in this conversation's debates.
  function debateTurns() {
    return state.order.map(id => state.rows.get(id)).filter(row => row && row.kind === 'debate')
      .flatMap(row => row.items.flatMap(item => item.turns || [])).filter(turn => turn.speaker !== 'claude');
  }

  // Each other model that spoke in this conversation's debates, by name, at its last turn.
  function debateModels() {
    const own = window.vcxModels.own(state.meta), models = new Map();
    for (const turn of debateTurns()) {
      const name = window.vcxModels.speaker(turn, state.meta);
      if (name !== own) models.set(name, turn);
    }
    return models;
  }

  // Another model's pills, as the session's own: its name and effort, its tokens, its week.
  function debateRow(name, turn) {
    const week = window.vcxModels.quota(turn, state.meta, state.quota || [])?.week || '';
    const percent = week.match(WEEK_USED), prompts = week.match(WEB_USED);
    const used = percent ? Number(percent[1]) : prompts && prompts[1] / prompts[2] * 100;
    const said = week.replace(QUOTA_RESET, '');
    return [
      { kind: `model:${name}`, text: name + (turn.effort ? ` - ${turn.effort}` : ''), color: debateColor(turn.speaker) },
      { kind: `tokens:${name}`, text: `${turn.tokens ? COMPACT_TOKENS.format(turn.tokens) : NO_FIGURE} tokens`, color: COLORS.tokens },
      { kind: `usage:${name}`, text: percent ? `${said} wk` : said || `${NO_FIGURE} wk`, title: week.match(QUOTA_RESET)?.[1], color: week ? usageHue(used) : COLORS.plain },
    ];
  }

  // The quota is read when a window shows a debate and at each new round, whose prompt it then counts.
  function askDebateQuota() {
    const rounds = debateTurns().length;
    if (rounds > shown.rounds) post({ type: 'quota' });
    shown.rounds = rounds;
  }

  function debateColor(speaker) {
    const color = window.vcxModels.COLORS[speaker];
    return color ? `rgb(${color})` : COLORS.plain;
  }

  function cut(words) {
    return words.length > LONGEST_CHIP_WORDS ? `${words.slice(0, LONGEST_CHIP_WORDS - 1)}…` : words;
  }

  // Swift `UpdateChip`: cut on a word, never inside one.
  function cutWords(words) {
    return words.length > LONGEST_CHIP_WORDS ? `${words.slice(0, LONGEST_CHIP_WORDS - 1).split(' ').slice(0, -1).join(' ')}…` : words;
  }

  // The bar's chips as plain data, in the Swift bar's order; after a debate, the model's, its tokens and its usage are
  // the first of the rows `models` holds, one per model.
  function chips() {
    const meta = state.meta, list = [];
    if (state.update) list.push({ kind: 'update', glide: true, label: 'updating', text: cutWords(state.update.words || ''), fraction: state.update.fraction || 0 });
    list.push({ kind: 'directory', text: directoryLabel(meta), color: COLORS.directory });
    const model = { kind: 'model', text: modelStatus(meta), color: COLORS.model, loading: modelLoading(meta) };
    const tokens = contextChip(meta), usage = showsUsage(meta) ? usageChip(meta) : null, others = [...debateModels()];
    if (others.length) list.push({ kind: 'models', rows: [[model, tokens, usage || { kind: 'usage', text: `${NO_FIGURE} wk`, color: COLORS.plain }], ...others.map(([name, turn]) => debateRow(name, turn))] });
    else list.push(model);
    if (meta.activeMode && meta.activeMode !== 'bypass') list.push({ kind: 'mode', text: 'ask', color: COLORS.mode });
    const counts = state.agentCounts || {};
    if (Object.values(counts).reduce((total, count) => total + count, 0) > 1) {
      const text = Object.entries(AGENT_LABELS).filter(([id]) => counts[id]).map(([id, label]) => `${counts[id]} ${label}`).join(', ');
      if (text) list.push({ kind: 'agents', text, color: debateColor('codex') });
    }
    if (!others.length) list.push(tokens, ...(usage ? [usage] : []));
    if (meta.branch) list.push({ kind: 'repo', text: repositoryLabel(meta), color: repositoryColor(meta) });
    if (meta.pullRequest) list.push({ kind: 'pullRequest', text: meta.pullRequest, color: COLORS.pullRequest });
    return list;
  }

  const CHIP_ACTIONS = {
    directory: () => post({ type: 'chooseDirectory' }),
    model: () => toggle('model'),
    mode: () => statusCommand('/perms '),
    tokens: () => openQuota(false),
    usage: () => openQuota(true),
    repo: () => post({ type: 'command', text: '/repo' }),
    pullRequest: () => state.meta.pullRequestURL && post({ type: 'open', href: state.meta.pullRequestURL }),
  };

  // A chip's fill: its Swift colour washed into white, as the status pill washes its sheet colour.
  function wash(color) {
    return `color-mix(in srgb, ${color} 22%, white)`;
  }

  function newChip(spec) {
    if (spec.glide) {
      const node = make('span', 'pill glide');
      const bar = make('div', 'pg');
      bar.setAttribute('role', 'progressbar');
      bar.append(make('div', 'pg-bar'));
      node.append(make('span'), bar);
      if (spec.kind === 'update') {
        node.addEventListener('pointerenter', () => showUpdateWords(true));
        node.addEventListener('pointerleave', () => showUpdateWords(false));
      }
      return node;
    }
    const action = CHIP_ACTIONS[spec.kind];
    const node = action ? button('pill react', '', action) : make('span', 'pill');
    node.append(make('span'));
    return node;
  }

  function drawGlide(node, label, text, fraction) {
    node.firstElementChild.replaceChildren(make('b', '', label));
    if (text) node.firstElementChild.append(make('span', 'dim', ' · '), text);
    progress(node.querySelector('.pg'), Math.round(Math.min(1, Math.max(0, fraction)) * 1000) / 10);
  }

  // Each chip stays the same node while its kind is in the bar, so a new word swaps in as the status pill does.
  function drawChip(spec) {
    const known = shown.chips.get(spec.kind);
    const node = known ? known.node : newChip(spec);
    node.dataset.chip = spec.kind;
    if (spec.glide) {
      drawGlide(node, spec.label, spec.text, spec.fraction);
    } else {
      node.style.setProperty('--tint', spec.color);
      node.classList.toggle('loading', !!spec.loading);
      if (spec.title) node.title = spec.title;
      else node.removeAttribute('title');
      if (known && known.text !== spec.text && spec.kind !== 'tokens') setPill(node, spec.text, wash(spec.color)).then(packBar);
      else {
        node.querySelector('span').textContent = spec.text;
        node.style.setProperty('--fill', wash(spec.color));
      }
    }
    shown.chips.set(spec.kind, { node, text: spec.text });
    return node;
  }

  function separator(kind) {
    if (!shown.separators.has(kind)) {
      const node = make('span', 'sep', '|');
      node.ariaHidden = 'true';
      shown.separators.set(kind, node);
    }
    return shown.separators.get(kind);
  }

  // One line per model, its pills joined by a rule that ends where the next column starts; a new line opens its height
  // as it fades in, so the message box glides up instead of jumping.
  function drawModels(spec) {
    const known = shown.chips.get(spec.kind), node = known ? known.node : make('div');
    node.dataset.group = spec.kind;
    const cells = spec.rows.flatMap(row => row.map((chip, index) => {
      const pill = drawChip(chip);
      pill.style.order = pill.style.marginRight = '';
      if (pill.parentElement?.classList.contains('cell')) return pill.parentElement;
      const cell = make('div', 'cell');
      cell.append(pill);
      if (index < row.length - 1) cell.append(make('i', 'rule'));
      return cell;
    }));
    const entering = shown.kinds ? cells.filter(cell => !node.contains(cell)) : [];
    if (cells.length !== node.children.length || cells.some((cell, index) => node.children[index] !== cell)) node.replaceChildren(...cells);
    shown.chips.set(spec.kind, { node });
    return { node, entering };
  }

  function openRows(cells) {
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const closed = still ? { opacity: 0 } : { opacity: 0, height: 0, marginTop: 0, overflow: 'clip' };
    for (const cell of cells) {
      // The session's own pills were in the bar already: only the other models' lines open.
      if (!cell.firstElementChild.dataset.chip.includes(':')) continue;
      const open = still ? { opacity: 1 } : { opacity: 1, height: `${cell.offsetHeight}px`, marginTop: getComputedStyle(cell).marginTop, overflow: 'clip' };
      cell.animate([closed, open], { duration: CHIP_SLIDE_MS, easing: 'ease-out' });
    }
  }

  let barObserver = null, barWidth = 0;

  // A chip's width once its word swap ends: `setPill` animates the width from the old word's.
  function finalWidth(node) {
    const grow = node.getAnimations().map(animation => animation.effect.getKeyframes().at(-1)?.width).find(Boolean);
    return grow ? parseFloat(grow) : node.getBoundingClientRect().width;
  }

  // Each chip goes on the first row it still fits in, so a short chip after a wrapped long one moves up, and a "|"
  // shows only between two chips of the same row. The bar's flex order places them; the last chip of a row takes the
  // rest of the row as its margin, so the browser breaks the row where this did.
  function packBar() {
    const bar = $('chips'), style = getComputedStyle(bar);
    const room = bar.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    const gap = parseFloat(style.columnGap) || 0;
    const live = [...bar.children].filter(node => !node.dataset.ghost);
    const chips = live.filter(node => !node.classList.contains('sep')), seps = live.filter(node => node.classList.contains('sep'));
    for (const node of live) Object.assign(node.style, { order: '', marginRight: '' });
    for (const sep of seps) sep.hidden = false;
    const sepWidth = seps.length ? seps[0].getBoundingClientRect().width : 0;
    const rows = [];
    for (const chip of chips) {
      const width = finalWidth(chip), step = gap + sepWidth + gap + width;
      const row = rows.find(row => row.used + step <= room);
      if (row) row.used += step, row.chips.push(chip);
      else rows.push({ used: width, chips: [chip] });
    }
    const shownSeps = new Set();
    let order = 0;
    for (const row of rows) {
      row.chips.forEach((chip, index) => {
        const before = row.chips[index - 1];
        const sep = before && shown.separators.get(CHIP_SIDES[before.dataset.chip] < 0 ? before.dataset.chip : chip.dataset.chip || chip.dataset.group);
        if (sep) sep.style.order = order++, shownSeps.add(sep);
        chip.style.order = order++;
      });
      if (row !== rows.at(-1)) row.chips.at(-1).style.marginRight = `${Math.max(0, Math.floor(room - row.used) - 1)}px`;
    }
    for (const sep of seps) sep.hidden = !shownSeps.has(sep);
    barWidth = bar.clientWidth;
    if (!barObserver) (barObserver = new ResizeObserver(() => bar.clientWidth !== barWidth && packBar())).observe(bar);
  }

  // Swift `statusBar`: a "|" between chips, after the update, before the others.
  function barNodes(list, models) {
    return list.flatMap(spec => {
      const chip = spec.rows ? models.node : drawChip(spec);
      if (spec.kind === 'directory') return [chip];
      return CHIP_SIDES[spec.kind] < 0 ? [chip, separator(spec.kind)] : [separator(spec.kind), chip];
    });
  }

  // A chip that comes or goes slides from its side as it fades, a separator only fades; opacity alone when motion is reduced.
  function slide(node, side, entering) {
    const still = !side || matchMedia('(prefers-reduced-motion: reduce)').matches;
    const away = still ? { opacity: 0 } : { opacity: 0, translate: `${side * 100}% 0` };
    const here = still ? { opacity: 1 } : { opacity: 1, translate: '0 0' };
    return node.animate(entering ? [away, here] : [here, away], { duration: CHIP_SLIDE_MS, easing: 'ease-out', fill: entering ? 'none' : 'forwards' });
  }

  // A chip that goes leaves its place at once and fades over it as the others glide to their new places.
  function drawBar() {
    const bar = $('chips'), list = chips(), kinds = new Set(list.flatMap(spec => [spec, ...(spec.rows || []).flat()]).map(spec => spec.kind)), before = shown.kinds;
    const placed = new Map([...bar.children].map(node => [node, { left: node.offsetLeft, top: node.offsetTop }]));
    const leaving = [];
    for (const [kind, known] of [...shown.chips]) {
      if (kinds.has(kind)) continue;
      shown.chips.delete(kind);
      if (before && CHIP_SIDES[kind] && placed.has(known.node)) leaving.push([known.node, CHIP_SIDES[kind]]);
      const sep = shown.separators.get(kind);
      if (before && CHIP_SIDES[kind] && placed.has(sep)) leaving.push([sep, 0]);
    }
    for (const kind of [...shown.separators.keys()]) if (!kinds.has(kind)) shown.separators.delete(kind);
    for (const [node] of leaving) {
      const at = placed.get(node);
      node.dataset.ghost = '1';
      Object.assign(node.style, { position: 'absolute', left: `${at.left}px`, top: `${at.top}px`, margin: '0', pointerEvents: 'none' });
    }
    const grouped = list.find(spec => spec.rows), models = grouped && drawModels(grouped);
    const nodes = barNodes(list, models);
    const wanted = [...nodes, ...[...bar.children].filter(node => node.dataset.ghost)];
    // app.js still draws its own chips into the bar on each state; they are replaced until it stops.
    if (wanted.length !== bar.children.length || wanted.some((node, index) => bar.children[index] !== node)) bar.replaceChildren(...wanted);
    packBar();
    if (models) openRows(models.entering);
    for (const [node, side] of leaving) slide(node, side, false).finished.then(() => node.remove(), () => {});
    const moved = before && (leaving.length > 0 || list.some(spec => CHIP_SIDES[spec.kind] && !before.has(spec.kind)));
    shown.kinds = kinds;
    if (!moved) return;
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    for (const node of nodes) {
      const from = placed.get(node);
      if (!from) slide(node, CHIP_SIDES[node.dataset.chip] || 0, true);
      else if (!still) {
        const x = from.left - node.offsetLeft, y = from.top - node.offsetTop;
        if (x || y) node.animate([{ translate: `${x}px ${y}px` }, { translate: '0 0' }], { duration: CHIP_SLIDE_MS, easing: 'ease-out', composite: 'add' });
      }
    }
  }

  // Swift `statusBar`'s overlay: the update's whole sentence in a bubble over the bar while the pointer is on its chip.
  function showUpdateWords(on) {
    const bubble = $('update-words'), chip = shown.chips.get('update')?.node;
    const showing = on && !!state.update && !!chip;
    if (showing) {
      // From the layout, not the chip's box: it may still be sliding in.
      const bar = $('chips'), at = bar.getBoundingClientRect();
      bubble.textContent = state.update.words || '';
      bubble.style.left = `${at.left + chip.offsetLeft}px`;
      bubble.style.bottom = `${innerHeight - at.top - chip.offsetTop + UPDATE_BUBBLE_GAP_PX}px`;
    }
    bubble.classList.toggle('on', showing);
  }

  function answer(request, decision) {
    answering = request.id;
    post({ type: 'answer', session: request.session, requestId: request.session ? request.id : undefined, rpcID: request.rpcID, method: request.method, result: { decision } });
    drawPermission();
  }

  // Swift `PermissionView`, in the bar dialog: the first pending approval; a question is drawn by the transcript's
  // question card.
  function drawPermission() {
    const request = (state.meta.requests || [])[0] || state.linkedRequests?.find(card => card.kind === 'approval');
    const card = $('permission');
    card.hidden = !request || request.kind !== 'approval';
    if (card.hidden) {
      shown.request = '';
      return card.replaceChildren();
    }
    const sent = answering === request.id;
    const head = make('div', 'bar'), name = make('div'), title = make('p', '', request.agent ? `${request.agent} · Permission requested` : 'Permission requested');
    name.append(title);
    head.append(name);
    const body = make('div', 'body');
    body.append(make('p', 'reason', request.reason), make('pre', 'detail', request.detail));
    const foot = make('div', 'foot');
    foot.append(...[['cancel', 'Cancel', 'ub outline first'], ['decline', 'Decline', 'ub outline'], ['accept', 'Allow', 'ub primary']].map(([decision, label, className]) => {
      const choice = button(className, label, () => answer(request, decision));
      choice.dataset.decision = decision;
      choice.disabled = sent || (decision === 'accept' && request.canAllow === false);
      return choice;
    }));
    card.dataset.request = request.id;
    card.replaceChildren(head, body, foot);
    oneLine(title, { min: TITLE_MIN_PX });
    if (shown.request === request.id) return;
    shown.request = request.id;
    if (!matchMedia('(prefers-reduced-motion: reduce)').matches) card.animate({ opacity: [0, 1], scale: [0.95, 1] }, { duration: DIALOG_POP_MS, easing: 'ease-out' });
  }

  function toggle(kind) {
    popover = popover === kind ? null : kind;
    previewed = null;
    drawPopover();
  }

  function openQuota(usage) {
    if (usage) post({ type: 'refresh', what: 'usage' });
    if (popover !== 'quota') post({ type: 'quota' });
    toggle('quota');
  }

  function command(text) {
    post({ type: 'command', text });
    popover = null;
    drawPopover();
  }

  const MODEL_PROVIDERS = [['claude', 'Claude'], ['codex', 'Codex'], ['qwen', 'Qwen'], ['agy', 'Antigravity']];

  // Swift `statusCommand`: the permission chip opens the composer's palette on its command.
  function statusCommand(text) {
    popover = null;
    drawPopover();
    showCommands(text, true);
  }

  function heading(text) {
    return make('p', 'heading', text);
  }

  // Swift `QuotaOverview`: the quota of the account this window runs on, then the deep skill's web prompts (no account).
  function quotaPanel() {
    const own = state.quotaAccount;
    const lines = (state.quota || []).filter(line => !own || !line.account || line.account === own);
    const panel = [make('p', 'vcx-title', 'Quota on this Mac')];
    if (!lines.length) panel.push(make('p', 'loading', 'Loading…'));
    else {
      const grid = make('table', 'vcx-table');
      grid.append(make('thead'), make('tbody'));
      table(grid)(lines.map(line => ({ Agent: line.agent, '5 hours': line.fiveHour, Week: line.week })));
      // The deep skill's web prompts apart from the agents on this Mac.
      const firstWeb = lines.findIndex(line => line.agent.endsWith(' web'));
      if (firstWeb > 0) grid.tBodies[0]?.rows[firstWeb]?.classList.add('web-first');
      panel.push(grid);
    }
    panel.push(button('link', "Change this window's model…", () => toggle('model')));
    return panel;
  }

  // What `listed` offers, for the model picker and the Settings sheet: its models (each kind's newest; an older one stays
  // listed while it is the one in use), the command picking one (it keeps the effort in use when the model has it, else
  // its default) and the efforts of the model in use.
  function modelOffer(listed) {
    const meta = state.meta, current = provider(meta);
    const catalog = listed === current ? meta : (meta.providerModels || {})[listed] || {};
    const aliases = catalog.modelAliases || {}, defaults = catalog.modelDefaultEfforts || {}, effortsOf = id => (catalog.modelEfforts || {})[id] || (catalog.modelEfforts || {})[aliases[id]] || [];
    const all = catalog.models || [], latest = catalog.latestModels || all;
    const inUse = listed === current ? all.find(id => id === meta.model || aliases[id] === meta.model) : undefined;
    const resolved = id => aliases[id] && aliases[id] !== id ? aliases[id] : '';
    const pick = id => {
      const efforts = effortsOf(id), effort = effectiveEffort(meta);
      const kept = efforts.includes(effort) ? effort : defaults[id] || defaults[resolved(id)] || efforts[0];
      return `/model ${listed} ${id}${efforts.length ? ` ${kept}` : ''}`;
    };
    const efforts = listed === current ? (meta.modelEfforts || {})[meta.model] || (inUse ? effortsOf(inUse) : []) : [];
    return { models: inUse && !latest.includes(inUse) ? [...latest, inUse] : latest, inUse, resolved, pick, efforts, own: catalog.defaultModel || '' };
  }

  // Every provider, model and effort as a click away, so no command is typed: a provider lists its models (the last ones
  // any session saw) and picking one switches the session.
  function modelPanel() {
    const meta = state.meta, current = provider(meta), listed = previewed || current, offer = modelOffer(listed);
    const choice = (label, chosen, action) => {
      const node = button('choice', label, action);
      node.setAttribute('aria-pressed', String(chosen));
      return node;
    };
    const providers = make('div', 'choices');
    providers.append(...MODEL_PROVIDERS.map(([name, label]) => choice(label, name === listed, () => {
      previewed = name;
      drawPopover();
    })));
    const panel = [heading('PROVIDER'), providers, heading('MODEL')];
    if (!offer.models.length && listed === current) panel.push(make('p', 'loading', 'Loading…'));
    else if (!offer.models.length) {
      // No session has listed this provider's models yet: they come once it runs.
      const label = MODEL_PROVIDERS.find(([name]) => name === listed)[1];
      const row = choice('', false, () => post({ type: 'command', text: `/model ${listed}` }));
      row.classList.add('model-row');
      row.append(make('span', 'name', `Switch to ${label}`));
      panel.push(row);
    }
    for (const id of offer.models) {
      const resolved = offer.resolved(id);
      const row = choice('', id === offer.inUse, () => command(offer.pick(id)));
      row.classList.add('model-row');
      row.append(make('span', 'name', resolved ? window.vcxModels.name(resolved) : id));
      if (resolved) row.append(make('span', 'own', id));
      panel.push(row);
    }
    if (offer.efforts.length) {
      const row = make('div', 'choices');
      row.append(...offer.efforts.map(effort => choice(effort, effort === effectiveEffort(meta), () => command(`/effort ${effort}`))));
      panel.push(heading('EFFORT'), row);
    }
    return panel;
  }

  const PANELS = { model: modelPanel, quota: quotaPanel };
  const ANCHORS = { model: 'model', quota: 'tokens' };

  // The single pick's list, opened above its chip: the status bar sits at the window's foot.
  function drawPopover() {
    const layer = $('popover');
    for (const node of $('chips').querySelectorAll('[aria-expanded]')) node.ariaExpanded = 'false';
    layer.hidden = !popover;
    if (!popover) return layer.replaceChildren();
    const anchor = $('chips').querySelector(`[data-chip="${ANCHORS[popover]}"]`) || $('chips');
    anchor.ariaExpanded = 'true';
    layer.dataset.kind = popover;
    layer.replaceChildren(...PANELS[popover]());
    const box = anchor.getBoundingClientRect();
    layer.style.setProperty('left', `${Math.max(POPOVER_GAP_PX, Math.min(box.left, innerWidth - layer.offsetWidth - POPOVER_GAP_PX))}px`);
    layer.style.setProperty('bottom', `${innerHeight - box.top + POPOVER_GAP_PX}px`);
  }

  // Swift `TaskBoard.groups`: projects in the order their first window opened, each keeping its windows' order.
  function groups(entries) {
    const order = [];
    for (const entry of entries) if (!order.includes(entry.group)) order.push(entry.group);
    return order.map(group => ({ group, entries: entries.filter(entry => entry.group === group) }));
  }

  // Fleet's sub-cards: inside a project, each sub-project's windows under its name, the project's own windows first.
  function subgroups(entries) {
    const order = [''];
    for (const entry of entries) if (!order.includes(entry.sub || '')) order.push(entry.sub || '');
    return order.map(sub => ({ sub, entries: entries.filter(entry => (entry.sub || '') === sub) })).filter(part => part.entries.length);
  }

  function taskCard(entry) {
    const card = make('button', 'card');
    card.type = 'button';
    card.dataset.card = entry.id;
    card.dataset.id = entry.id;
    card.append(make('span', 'name'));
    paintCard(card, entry);
    return card;
  }

  function paintCard(card, entry) {
    const name = card.querySelector('.name');
    card.dataset.state = entry.state;
    card.style.setProperty('--full', TASK_COLORS[entry.state]);
    card.toggleAttribute('aria-current', Boolean(entry.current));
    card.setAttribute('aria-label', `${entry.task}, ${TASK_STATES[entry.state]}`);
    if (name.textContent !== entry.task) name.textContent = entry.task;
  }

  function drawTasks() {
    const entries = (state.tasks || []).filter(entry => TASK_STATES[entry.state]);
    const signature = JSON.stringify(entries);
    if (signature === shown.tasks) return;
    shown.tasks = signature;
    const tasks = $('tasks'), bar = tasks.querySelector('.bar');
    // The same cards in the same places (a state, a name or the current window changed): they are repainted where
    // they stand, so the bar keeps its nodes, its scroll and its scroll bar instead of being rebuilt under the pointer.
    const places = JSON.stringify(entries.map(entry => [entry.id, entry.group, entry.sub || '']));
    if (places === shown.taskPlaces) {
      for (const entry of entries) paintCard(bar.querySelector(`.card[data-id="${CSS.escape(entry.id)}"]:not([data-ghost])`), entry);
      return;
    }
    shown.taskPlaces = places;
    tasks.querySelector('header .count').textContent = entries.length ? String(entries.length) : '';
    const grouped = groups(entries);
    bar.replaceChildren(...grouped.map(group => {
      const section = make('section', 'bar-group');
      if (grouped.length > 1) section.append(make('h2', 'bar-head', group.group.split('/').filter(Boolean).pop() || 'Uncategorized'));
      section.append(...subgroups(group.entries).flatMap(part => [...(part.sub ? [make('div', 'bar-sub', part.sub)] : []), ...part.entries.map(taskCard)]));
      return section;
    }));
    bar.hidden = !entries.length;
  }

  // The commands the composer offers, without the provider's skills or the terminal's own (Swift `capabilityCommands`).
  function capabilityCommands() {
    const provided = new Set((state.meta.providerCommands || []).map(command => command.name));
    const builtins = state.meta.builtinCommands || [];
    const names = new Set();
    return (window.vcxCatalog ? window.vcxCatalog() : []).filter(command => !(command.source || '').endsWith(' terminal')
      && (!provided.has(command.name) || builtins.includes(command.name.slice(1))) && !names.has(command.name) && names.add(command.name));
  }

  function byName(left, right) {
    return left.name.localeCompare(right.name, undefined, { numeric: true, sensitivity: 'base' });
  }

  // Swift `capabilityItems`: each list as name and detail, a hook's events gathered under its name.
  function capabilityItems(title) {
    const meta = state.meta;
    if (title === 'Commands') return capabilityCommands().map(command => ({ name: command.name.slice(1), detail: command.detail || '' })).sort(byName);
    if (title === 'RAG') {
      // The heading each line sits under in its ERRORS file, read by the core (Swift `ErrorsRecall.section`).
      const sections = meta.recalledRuleSections || {};
      return (meta.recalledRules || []).map(rule => {
        const date = rule.match(RULE_DATE);
        return { name: sections[rule] || 'ERRORS line', detail: date ? rule.slice(date[0].length) : rule, rule };
      });
    }
    const items = (({ Hooks: meta.hooks, Skills: meta.skills, MCP: meta.mcp, Instructions: meta.instructions })[title] || []).map(value => {
      const parts = value.split(' · '), name = parts[0];
      const summary = parts.slice(1).filter(part => title !== 'Hooks' || part !== 'trusted').join(' · ');
      if (title === 'Instructions') return { name: value.split('/').pop(), detail: value };
      if (title === 'Skills') return { name, detail: ((meta.providerCommands || []).find(command => command.name === `/${name}`) || {}).detail || 'Provider skill' };
      return { name, detail: summary || (title === 'Hooks' ? 'Provider hook' : 'Configured MCP server') };
    });
    if (title !== 'Hooks') return items;
    const grouped = [];
    for (const item of items) {
      const known = grouped.find(other => other.name === item.name);
      if (known) known.detail += `\n\n${item.detail}`;
      else grouped.push({ ...item });
    }
    return grouped;
  }

  function capabilityCount(title) {
    const meta = state.meta;
    const listed = { Skills: meta.skills, MCP: meta.mcp, Instructions: meta.instructions, RAG: meta.recalledRules }[title];
    return listed ? listed.length : capabilityItems(title).length;
  }

  function drawSession() {
    for (const card of $('settings').querySelectorAll('.card[data-count]')) {
      const count = String(capabilityCount(card.dataset.card));
      card.dataset.count = count;
      const digits = card.querySelector('.num > span');
      if (digits) digits.textContent = count;
    }
    const id = state.meta.threadID;
    const copy = $('session-id');
    copy.disabled = !id;
  }

  function itemRow(title, item) {
    const row = make('div', 'item');
    row.append(make('b', 'name', item.name));
    if (title === 'Hooks') {
      for (const detail of item.detail.split('\n\n')) {
        const line = make('div', 'line');
        line.append(make('span', '', detail.split(' · ')[0]));
        if (detail.split(' · ').includes('disabled')) line.append(make('span', 'off', 'disabled'));
        row.append(line);
      }
    } else if (item.detail) row.append(make('p', 'detail', item.detail));
    if (title === 'Instructions') row.addEventListener('click', () => post({ type: 'open', href: item.detail }));
    return row;
  }

  // Swift `RoundButton`: 34 pt round, raised, its cross 17.5 pt.
  function roundButton(label, action) {
    const node = button('round react', '', action);
    node.innerHTML = icon('close');
    node.ariaLabel = label;
    return node;
  }

  // Swift `CapabilityPopup`, as a panel of the sheet: the list with its search, which keeps what was typed while the
  // session changes under it; a long text shows whole under the pointer.
  function capabilityList(title) {
    const typed = $('settings').querySelector(`.panel[data-tab="${title}"] .find input`)?.value || '';
    const find = make('label', 'find');
    find.innerHTML = '<input type="search">';
    const input = find.querySelector('input');
    input.placeholder = `Search ${(SETTINGS_LABELS[title] || title).toLowerCase()}`;
    input.value = typed;
    const items = capabilityItems(title).sort(byName).map(item => ({ ...item, el: itemRow(title, item) }));
    const list = make('div', 'items');
    list.append(...items.map(item => item.el));
    const none = make('p', 'none');
    const block = make('div', 'cap');
    block.append(find, list, none);
    tableFilter({ find, at: null, rows: items, text: item => `${item.name} ${item.detail}`, show: (item, on) => { item.el.hidden = !on; } });
    const tell = () => {
      const empty = !items.some(item => !item.el.hidden);
      none.hidden = !empty;
      none.textContent = input.value ? 'No matches' : title === 'RAG' ? 'No ERRORS line sent yet' : 'None reported';
    };
    input.addEventListener('input', tell);
    if (typed) input.dispatchEvent(new Event('input'));
    tell();
    return [block];
  }

  // ---- Effect: priority list reordered by drag (WT-040) ----
  // A press on an item and a move of 4 px or more starts the drag; the item follows the pointer, held inside the
  // list, and the place it would take is the nearest one. `change(items)` hears the new order. The window listens
  // only while an item is pressed: the sheet draws a new list each time the settings change.
  function rankList(list, { slide = 200, change } = {}) {
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches, curve = 'cubic-bezier(.2, .8, .2, 1)';
    let held = null;
    const items = () => [...list.querySelectorAll('.item')];
    const move = e => {
      const h = held;
      if (!h) return;
      const dy = Math.max(-h.i * h.pitch, Math.min((h.all.length - 1 - h.i) * h.pitch, e.clientY - h.y));
      if (!h.moved && Math.abs(dy) < 4) return;
      if (!h.moved) { h.moved = true; h.item.classList.add('held'); }
      h.dy = dy; h.to = Math.round(h.i + dy / h.pitch);
      h.item.style.transform = `translateY(${dy}px)`;
      h.all.forEach((el, j) => {
        if (el === h.item) return;
        const shift = h.i < j && j <= h.to ? -h.pitch : h.to <= j && j < h.i ? h.pitch : 0;
        el.style.transition = still ? 'none' : `transform ${slide}ms ${curve}, background-color 150ms`;
        el.style.transform = shift ? `translateY(${shift}px)` : '';
      });
    };
    const drop = () => {
      const h = held;
      held = null;
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', drop);
      removeEventListener('pointercancel', drop);
      if (!h?.moved) return;
      h.item.classList.remove('held');
      for (const el of h.all) { el.style.transition = 'none'; el.style.transform = ''; }
      const places = [...list.querySelectorAll('.place')], order = h.all.filter(el => el !== h.item);
      order.splice(h.to, 0, h.item);
      order.forEach((el, j) => places[j].append(el));
      void list.offsetHeight;
      for (const el of h.all) el.style.transition = '';
      // the item let go glides from where the pointer left it into its place
      const off = h.dy - (h.to - h.i) * h.pitch;
      if (off && !still) h.item.animate([{ transform: `translateY(${off}px)` }, { transform: 'none' }], { duration: slide, easing: curve });
      if (h.to !== h.i) change?.(order);
    };
    list.addEventListener('pointerdown', e => {
      const item = e.target.closest('.item');
      if (!item || e.button) return;
      const all = items(), i = all.indexOf(item);
      held = { item, all, i, y: e.clientY, to: i, dy: 0, moved: false, pitch: all.length > 1 ? all[1].getBoundingClientRect().top - all[0].getBoundingClientRect().top : 0 };
      addEventListener('pointermove', move);
      addEventListener('pointerup', drop);
      addEventListener('pointercancel', drop);
    });
  }
  // ---- End of effect ----

  // Swift `SettingsPopup`, as the bar dialog (WT-072): the side bar of cards (WT-050) picks a panel, its glass running
  // into it; every part of a panel is a block (WT-080).
  function settingsSheet() {
    const node = make('section', 'dialog');
    node.id = 'settings';
    node.hidden = true;
    node.role = 'dialog';
    node.ariaLabel = 'Settings';
    const bar = make('header', 'bar');
    const title = make('div');
    title.append(make('p', '', 'Settings'));
    const copy = make('button', 'b b-outline');
    copy.type = 'button';
    copy.id = 'session-id';
    copy.innerHTML = `<span><b>SESSION ID</b><b hidden>COPIED</b></span>${icon('copy')}${icon('check').replace('<svg', '<svg hidden')}`;
    copyCheck(copy, () => state.meta.threadID || '');
    bar.append(title, copy, roundButton('Close settings', closeSettings));
    const nav = make('nav', 'side');
    nav.ariaLabel = 'Settings section';
    for (const [group, names] of SETTINGS_GROUPS) {
      const section = make('section', 'bar-group');
      section.append(make('h2', 'bar-head', group));
      for (const name of names) {
        const card = make('button', 'card');
        card.type = 'button';
        card.dataset.card = name;
        if (CAPABILITY_TITLES.includes(name)) card.dataset.count = '0';
        card.innerHTML = `<span class="card-glass" aria-hidden="true"></span>${icon(SETTINGS_GLYPHS[name], 'glyph')}`;
        card.append(make('span', 'name', SETTINGS_LABELS[name] || name));
        section.append(card);
      }
      nav.append(section);
    }
    const panels = make('div', 'panels');
    for (const name of SETTINGS_TABS) {
      const panel = make('div', 'panel');
      panel.dataset.tab = name;
      panel.role = 'region';
      panel.ariaLabel = name;
      panels.append(panel);
    }
    const body = make('div', 'body');
    body.append(nav, panels);
    node.append(bar, body);
    sheet.choose = cardBar(nav, { onChoose: card => showPanel(card.dataset.card) });
    return node;
  }

  function showPanel(name) {
    sheet.tab = name;
    for (const panel of $('settings').querySelectorAll('.panel')) panel.classList.toggle('on', panel.dataset.tab === name);
  }

  function openSettings(tab = SETTINGS_TABS[0]) {
    const opening = !sheet.open;
    popover = null;
    drawPopover();
    sheet.open = true;
    sheet.signature = '';
    sheet.adding = false;
    $('settings-veil').hidden = false;
    // The core answers with the accounts, the limits, Qwen and what runs in the background.
    post({ type: 'settings' });
    // Each account's week, for its block.
    post({ type: 'quota' });
    // The other providers' model lists, for each login's default model.
    post({ type: 'refresh', what: 'providers' });
    drawSettings();
    sheet.choose($('settings').querySelector(`.card[data-card="${tab}"]`));
    showPanel(tab);
    $('settings').focus();
    if (opening) zoomSheet(true);
  }

  function closeSettings() {
    pickShortcut(null);
    if (!sheet.open) return;
    sheet.open = false;
    zoomSheet(false);
  }

  // ---- Effect: zoom and blur popup (template 22) ----
  // Opens or closes the sheet and its veil on one clock and one curve. Opening, the sheet settles from ZOOM_FROM of its
  // size to its own, unblurring and fading in from 0; held for its first paint, else that paint eats the start of the
  // zoom. Closing, it grows back, blurs and fades out.
  function zoomSheet(open) {
    const node = $('settings'), veil = $('settings-veil');
    sheet.motions?.forEach(motion => motion.cancel());
    node.hidden = veil.hidden = false;
    node.style.pointerEvents = veil.style.pointerEvents = open ? '' : 'none';
    const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
    const shut = still ? { opacity: 0 } : { opacity: 0, scale: ZOOM_FROM, filter: `blur(${ZOOM_BLUR_PX}px)` };
    const shown = still ? { opacity: 1 } : { opacity: 1, scale: 1, filter: 'blur(0)' };
    const way = { duration: still ? REDUCED_MOTION_MS : open ? ZOOM_IN_MS : ZOOM_OUT_MS, easing: open ? ZOOM_IN_EASING : ZOOM_OUT_EASING, fill: 'both' };
    const motions = [veil.animate({ opacity: open ? [0, 1] : [1, 0] }, way), node.animate(open ? [shut, shown] : [shown, shut], way)];
    sheet.motions = motions;
    if (open) {
      motions.forEach(motion => motion.pause());
      // A check that finished them meanwhile must not see them start again.
      requestAnimationFrame(() => requestAnimationFrame(() => motions.forEach(motion => motion.playState === 'paused' && motion.play())));
    }
    Promise.all(motions.map(motion => motion.finished)).then(() => {
      motions.forEach(motion => motion.cancel());
      sheet.motions = null;
      if (!open) node.hidden = veil.hidden = true;
    }, () => {});
  }
  // ---- End of effect ----

  // Swift `showCommands`: the command goes into the composer, which opens its palette on it.
  function showCommands(text, keepEmpty = false) {
    closeSettings();
    window.composer.showCommands(text, keepEmpty);
  }

  // A block of the panel (WT-080): its name on a grey band, then what it holds; `side` goes on the band's right.
  function part(name, children, side) {
    const block = make('div', 'part');
    if (name) {
      const band = make('p', 'band');
      band.append(make('span', '', name));
      if (side) band.append(typeof side === 'string' ? make('span', 'band-side', side) : side);
      block.append(band);
    }
    const body = make('div', 'part-body');
    body.append(...children);
    block.append(body);
    return block;
  }

  // A settings click runs its command behind the sheet, which stays open: nothing goes through the composer.
  function act(text) {
    post({ type: 'command', text });
    setTimeout(() => post({ type: 'settings' }), READ_BACK_MS);
  }

  // Swift `SettingsPopup.setting`: the name on the left, the value on the right. This one only tells.
  function fact(name, value, code = false) {
    const row = make('div', 'fact still');
    row.append(make('span', 'key', name), make('span', code ? 'val code' : 'val', value));
    return row;
  }

  // A setting with few values, each `[label, chosen, command]`: the model picker's chips on the row's right, the one in
  // use pressed, a click on another runs its command.
  function options(name, list) {
    const row = make('div', 'fact still'), group = make('div', 'choices');
    group.role = 'group';
    group.ariaLabel = name;
    group.append(...list.map(([label, chosen, text]) => {
      const node = button('choice', label, () => chosen || act(text));
      node.setAttribute('aria-pressed', String(chosen));
      return node;
    }));
    row.append(make('span', 'key', name), group);
    return row;
  }

  // A setting he types: Return or the button runs what `command` makes of the text (nothing: the text is not sent).
  // A secret shows as dots and leaves the field once sent.
  function entry(name, { value = '', placeholder = '', verb = 'Set', secret = false }, command) {
    const row = make('label', 'fact still entry'), field = make('input', secret ? 'secret' : '');
    Object.assign(field, { type: 'text', value, placeholder, spellcheck: false, autocomplete: 'off' });
    const send = () => {
      const text = command(field.value.trim());
      if (!text) return;
      if (secret) field.value = '';
      field.blur();
      act(text);
    };
    field.addEventListener('keydown', event => event.key === 'Enter' && (event.preventDefault(), send()));
    row.append(make('span', 'key', name), field, button('choice', verb, send));
    return row;
  }

  function capitalized(word) {
    return word ? word[0].toUpperCase() + word.slice(1) : '';
  }

  function waiting(text) {
    return [part('', [make('p', 'none', text)])];
  }

  // The window's status bar, pill for pill, in the sheet's rows, the running model first. It only tells: each one is
  // changed from its pill.
  function sessionSettings() {
    const shown = chips().flatMap(chip => chip.rows ? chip.rows[0] : [chip]).filter(chip => PILL_NAMES[chip.kind]).sort((a, b) => (b.kind === 'model') - (a.kind === 'model'));
    return [part('This window', shown.map(chip => fact(PILL_NAMES[chip.kind], chip.text)))];
  }

  // The share an account's quota line reads for one window (`week`, `fiveHour`); none for a dash or a problem.
  function usedShare(id, window) {
    const used = (state.quota || []).map(line => line.account === id && String(line[window] || '').match(WEEK_USED)).find(Boolean);
    return used ? Number(used[1]) : null;
  }

  // A share as the usage pill tells it: `40% wk`, in the pill's hue for that share.
  function usagePill(share, label) {
    const pill = make('span', 'band-side week', `${share}% ${label}`);
    pill.style.setProperty('--tint', usageHue(share));
    return pill;
  }

  function weekUsage(id) {
    const share = usedShare(id, 'week');
    return share === null ? '' : usagePill(share, 'wk');
  }

  // A resting account whose 5-hour share passes its week's rests on the 5-hour limit: that share is the one it shows.
  function fallbackUsage(account) {
    const week = usedShare(account.id, 'week'), hours = usedShare(account.id, 'fiveHour');
    const resting = (account.availableAfter || 0) * MS_PER_SECOND > clock();
    if (resting && hours !== null && (week === null || hours > week)) return usagePill(hours, '5h');
    return week === null ? '' : usagePill(week, 'wk');
  }

  // A block he can change: a click anywhere on it swaps what it tells for what he can set or delete, and its band
  // closes it again. The block eases to its new height instead of jumping.
  function block(id, name, side, told, edited) {
    const open = sheet.editing === id;
    const node = part(name, open ? edited : told, open ? 'Done' : side);
    const handle = open ? node.firstChild : node;
    node.dataset.block = id;
    node.classList.toggle('editing', open);
    handle.classList.add('opens');
    handle.role = 'button';
    handle.tabIndex = 0;
    handle.ariaExpanded = String(open);
    const flip = () => {
      const from = node.offsetHeight, still = matchMedia('(prefers-reduced-motion: reduce)').matches;
      sheet.editing = open ? null : id;
      redrawSettings();
      const drawn = [...$('settings').querySelectorAll('.part')].find(shown => shown.dataset.block === id);
      if (!drawn) return;
      drawn.animate(still ? { opacity: [0, 1] } : { height: [`${from}px`, `${drawn.offsetHeight}px`] }, { duration: still ? REDUCED_MOTION_MS : BLOCK_SWAP_MS, easing: 'ease-out' });
      (drawn.matches('.opens') ? drawn : drawn.querySelector('.opens')).focus();
    };
    handle.addEventListener('click', flip);
    handle.addEventListener('keydown', event => event.target === handle && (event.key === 'Enter' || event.key === ' ') && (event.preventDefault(), flip()));
    return node;
  }

  function removal(name, text) {
    const row = choice('Delete', name, () => askRemoval(row, name, text));
    row.classList.add('danger');
    return row;
  }

  // Deleting asks first, in a small popover under the row (the pill that asks before it is removed): Keep, Escape or a
  // press outside leave it there, Delete runs `text`.
  function askRemoval(row, name, text) {
    const ask = $('settings-ask'), at = row.getBoundingClientRect(), way = { duration: matchMedia('(prefers-reduced-motion: reduce)').matches ? 1 : ASK_POP_MS, easing: 'ease-out' };
    const outside = event => ask.contains(event.target) || close();
    const close = () => {
      if (!sheet.ask) return;
      sheet.ask = null;
      document.removeEventListener('pointerdown', outside, true);
      ask.animate({ opacity: [1, 0], scale: [1, 0.95] }, { ...way, fill: 'forwards' }).finished.then(fade => {
        ask.hidden = !sheet.ask;
        fade.cancel();
      });
    };
    const foot = make('div');
    foot.append(button('keep', 'Keep', close), button('drop', 'Delete', () => {
      close();
      act(text);
    }));
    ask.replaceChildren(make('p', '', `Delete ${name} from VCX?`), foot);
    ask.style.left = `${at.left}px`;
    ask.style.top = `${at.bottom + ASK_GAP_PX}px`;
    ask.hidden = false;
    sheet.ask = close;
    document.addEventListener('pointerdown', outside, true);
    ask.animate({ opacity: [0, 1], scale: [0.95, 1], translate: [`0 -${ASK_RISE_PX}px`, '0 0'] }, way);
    foot.firstChild.focus();
  }

  // What he changed on a connection that is no login (Qwen, a server he added, Antigravity), by its id.
  function kept(known, id) {
    return (known.connections || {})[id] || {};
  }

  // One block of the Accounts tab, whatever it connects to (a Claude or Codex login, a token, a local model,
  // Antigravity): its provider and `told` while closed; open, its name, the `settings` that are its own, its state and
  // its deletion, each changed through the same `/account` command.
  function connection({ id, name, provider, enabled, side, told, settings = [], used = false }) {
    const node = block(id, name, enabled ? side : 'Disabled', [fact('Provider', provider), ...told], [
      entry('Name', { value: name, verb: 'Rename' }, typed => typed && typed !== name && `/account rename ${id} ${typed}`),
      ...settings,
      options('State', [['Enabled', enabled, `/account enable ${id}`], ['Disabled', !enabled, `/account disable ${id}`]]),
      removal(name, `/account remove ${id}`),
    ]);
    node.classList.toggle('in-use', used);
    return node;
  }

  function login(account, known) {
    const signIn = SIGN_IN_PROVIDERS.includes(account.provider);
    return { ...account, provider: capitalized(account.provider), side: weekUsage(account.id), used: account.id === known.accountId, told: [
      signIn && fact('Account', account.tokenEnding ? `Token …${account.tokenEnding}` : account.signedIn || 'Not signed in'),
      account.model && fact('Default model', window.vcxModels.name(account.model)),
    ].filter(Boolean), settings: [defaultModel(account)] };
  }

  // The model the login's windows open on, picked among its provider's models as the model picker lists them.
  function defaultModel(account) {
    const offer = modelOffer(account.provider), set = account.model || '';
    const models = set && !offer.models.includes(set) ? [...offer.models, set] : offer.models;
    if (!models.length) return entry('Default model', { value: set, placeholder: 'Provider default' }, typed => typed !== set && `/account model ${account.id} ${typed || 'default'}`);
    // The provider's own default as its catalog names it now (Claude's `default` alias, Codex's `isDefault`, Antigravity's first model).
    const own = offer.own && window.vcxModels.name(offer.resolved(offer.own) || offer.own);
    return options('Default model', [[own ? `Default: ${own}` : 'Default', !set, `/account model ${account.id} default`],
      ...models.map(id => [window.vcxModels.name(offer.resolved(id) || id), id === set, `/account model ${account.id} ${id}`])]);
  }

  // A subscription like Claude's or Codex's, on the login agy itself keeps; none once he deleted it.
  function antigravity(known) {
    const own = kept(known, 'agy');
    if (own.removed) return [];
    const model = { id: 'agy', provider: 'agy', model: own.model };
    return [{ id: 'agy', name: own.name || BUILT_IN.agy, provider: BUILT_IN.agy, enabled: own.enabled !== false, side: weekUsage('agy'), told: [fact('Account', (known.agy || {}).signedIn || 'Not signed in'), own.model && fact('Default model', window.vcxModels.name(own.model))].filter(Boolean), settings: [defaultModel(model)] }];
  }

  function accountSettings() {
    const known = state.settings;
    if (!known) return waiting('Reading the accounts…');
    const parts = [...(known.accounts || []).map(account => login(account, known)), ...localModels(known), ...antigravity(known)].map(connection);
    if (state.login) parts.push(signInStatus(state.login));
    parts.push(addConnection());
    return parts;
  }

  // Swift `loginStatus` inside the sheet, which covers the one above the composer: what a sign-in says, and its way out.
  function signInStatus(login) {
    return part(login.signingIn ? 'Account sign-in' : 'Account status', [
      make('p', 'about said', login.text),
      choice(login.signingIn ? 'Cancel' : 'Dismiss', '', () => {
        act(login.signingIn ? '/login cancel' : '/login dismiss');
        state.login = null;
        drawLogin();
        redrawSettings();
      }),
    ]);
  }

  // The host and port of a URL, as a connection is named.
  function authority(url) {
    const rest = String(url).split('://').slice(1).join('://');
    return rest.split(/[/?#]/)[0] || String(url);
  }

  // Only the local models he has: the endpoint Qwen talks to (Qwen itself, unless he deleted it) and the servers he
  // added, each with the state of its service. The PC's other services stay out of the sheet until he adds one.
  function localModels(known) {
    const qwen = known.qwen || {}, meta = state.meta || {}, live = provider(meta) === 'qwen';
    // A window that does not run Qwen shows what its last Qwen window read (`providerModels`, remembered per provider).
    const read = live ? meta : ((meta.providerModels || {}).qwen || {});
    const base = url => String(url).replace(/\/(v1\/chat\/completions|api\/chat)$/, '').replace(/\/+$/, '');
    const servers = qwen.servers || [];
    const mine = kept(known, 'qwen').removed ? '' : base(qwen.url || '');
    const services = (read.modelServices || []).filter(service => service && service.url);
    // The endpoint Qwen is set to has its block even before any window read what it serves.
    if (mine && !services.some(service => base(service.url) === mine)) services.unshift({ name: authority(qwen.url), url: qwen.url, answering: false, models: [], unread: true });
    for (const url of servers) {
      if (!services.some(service => base(service.url) === base(url))) services.push({ name: authority(url), url, answering: false, models: [], unread: true });
    }
    return services.filter(service => base(service.url) === mine || servers.some(url => base(url) === base(service.url))).map(service => {
      const used = base(service.url) === mine;
      // Qwen is the endpoint it runs on; another server goes by the URL he added it under.
      const id = used ? 'qwen' : servers.find(url => base(url) === base(service.url)), own = kept(known, id);
      const told = [fact('Endpoint', service.url, true)];
      // The model is the model pill's to set: the block only tells which one runs.
      if (used) told.push(fact('Proxy', qwen.proxy || 'None'), fact('Model', qwen.model || ''));
      const settings = used ? [entry('Endpoint', { value: service.url }, url => url && url !== service.url && `/qwen url ${url}`),
        entry('Proxy', { value: qwen.proxy || '', placeholder: 'None' }, proxy => `/qwen proxy ${proxy || 'none'}`)] : [choice('Endpoint', 'Use this one', () => act(`/qwen url ${service.url}`))];
      const side = used ? 'In use' : service.answering ? 'Answering' : service.unread ? 'Not read yet' : 'No answer';
      return { id, name: own.name || `${BUILT_IN.qwen} · ${service.name}`, provider: BUILT_IN.qwen, enabled: own.enabled !== false, side, told, settings };
    });
  }

  // The one way in, under everything: a subscription (Claude or Codex) by sign-in, Claude by a token, a local model
  // behind a URL, or Qwen or Antigravity again once he deleted it.
  function addConnection() {
    if (!sheet.adding) {
      return part('Add', [choice('Add model or connection', 'Claude, Codex or a local URL', () => {
        sheet.adding = true;
        redrawSettings();
      })]);
    }
    return part('Add', [
      choice('Claude account', 'Subscription sign-in', () => act('/login claude')),
      choice('Codex account', 'Subscription sign-in', () => act('/login codex')),
      entry('Claude token', { placeholder: 'What claude setup-token prints', verb: 'Add', secret: true }, token => token && `/login claude ${token}`),
      entry('Local model', { placeholder: 'URL of a service to talk to', verb: 'Add' }, url => url && `/qwen server add ${url}`),
      ...Object.entries(BUILT_IN).filter(([id]) => kept(state.settings || {}, id).removed).map(([id, name]) => choice(name, 'Built into VCX', () => act(`/account add ${id}`))),
      choice('Cancel', '', () => {
        sheet.adding = false;
        redrawSettings();
      }),
    ], 'Choose one');
  }

  // A settings row whose click runs `run`, tinted under the pointer.
  function choice(name, value, run, code = false) {
    const node = make('div', 'fact');
    node.role = 'button';
    node.tabIndex = 0;
    node.append(make('span', 'key', name), make('span', code ? 'val code' : 'val', value));
    const fire = () => run();
    node.addEventListener('click', fire);
    node.addEventListener('keydown', event => (event.key === 'Enter' || event.key === ' ') && (event.preventDefault(), fire()));
    return node;
  }

  function redrawSettings() {
    sheet.signature = '';
    drawSettings();
  }

  // The fallback order (WT-040): a drop saves it through `/fallback`, then reads it back.
  function fallbackSettings() {
    const known = state.settings;
    if (!known || !known.fallbackOrder) return waiting('Reading the accounts…');
    // What a fallback may pick: his enabled Claude and Codex accounts. The rest runs only in a window set to it.
    const chained = account => account.enabled && SIGN_IN_PROVIDERS.includes(account.provider);
    const place = (account, index) => {
      const row = make('div', 'place'), item = make('div', 'item'), week = fallbackUsage(account), ranked = index !== undefined;
      item.dataset.id = account.id;
      item.classList.toggle('off', !account.enabled);
      if (ranked) item.innerHTML = icon('grip', 'grip');
      item.append(make('b', '', account.name), make('span', 'kind', capitalized(account.provider)));
      if (!account.enabled) item.append(make('span', 'state', 'Disabled'));
      else if (week) item.append(week);
      if (ranked) {
        item.insertAdjacentHTML('beforeend', icon('grip', 'grip'));
        row.append(make('span', 'num', String(index + 1)));
      }
      row.append(item);
      return row;
    };
    const list = make('div', 'rank'), others = make('div', 'rank fixed');
    list.append(...known.fallbackOrder.filter(chained).map((account, index) => place(account, index)));
    others.append(...known.fallbackOrder.filter(account => !chained(account)).map(account => place(account)));
    // The saved order names every account: those outside the chain keep their places after it.
    rankList(list, { change: items => saveFallbackOrder([...items, ...others.querySelectorAll('.item')].map(item => item.dataset.id)) });
    return [
      part('Order', [list], 'Drag to reorder'),
      part('Outside the chain', [others], 'Manual change only'),
      part('', [make('p', 'about', `When an account reaches its usage limit mid-turn, the next enabled account down this list takes the last prompt, with up to ${RECENT_KB} KB of the recent conversation. A window set to one provider tries that provider's accounts first.`)]),
    ];
  }

  function saveFallbackOrder(ids) {
    sheet.pendingOrder = ids;
    state.settings = ordered(state.settings);
    command(`/fallback ${ids.join(' ')}`);
    setTimeout(() => post({ type: 'settings' }), READ_BACK_MS);
  }

  // Until the core sends the order he dropped, that order stands over what it sends.
  function ordered(settings) {
    const ids = sheet.pendingOrder;
    if (!ids || !settings || !settings.fallbackOrder) return settings;
    if (settings.fallbackOrder.map(account => account.id).join() === ids.join()) {
      sheet.pendingOrder = null;
      return settings;
    }
    const place = account => (ids.includes(account.id) ? ids.indexOf(account.id) : ids.length);
    return { ...settings, fallbackOrder: [...settings.fallbackOrder].sort((a, b) => place(a) - place(b)) };
  }

  function job(title, status, detail) {
    return part(title, [make('p', 'about', detail)], status);
  }

  function backgroundJobs() {
    const known = state.settings || {}, meta = state.meta, account = known.account || 'the account';
    const running = meta.backgroundTasks || 0;
    // Only Claude reports what it left running and starts a turn when one ends.
    const tasks = provider(meta) === 'claude'
      ? [job('Agent background tasks', running ? `${running} running` : 'None running', `Commands and subagents Claude left running after its reply. Subagents keep spending ${account}'s tokens; when either finishes, Claude starts a turn by itself.`)]
      : [part('', [make('p', 'about', 'Nothing in this window: only Claude leaves work running after its reply.')])];
    return [
      part('', [make('p', 'about', 'Work VCX starts without a prompt from you. Each one spends tokens on the account named.')]),
      ...tasks,
    ];
  }

  // The keyboard shortcuts (WT-121), a block per group. A click picks a row; in the picked row a click on the keys
  // records new ones, and a click on the name edits it.
  function shortcutRows() {
    const groups = window.vcxKeys.groups, picked = keysPanel.picked;
    return groups.map(([title, rows]) => {
      const here = rows.find(row => row.id === picked);
      const hint = here ? keysPanel.said || KEYS_HINTS[keysPanel.editing === 'keys' && here.kind === 'click' ? 'click' : keysPanel.editing || 'picked'] : undefined;
      return part(title, rows.map(shortcutRow), hint);
    });
  }

  function shortcutRow(row) {
    const picked = keysPanel.picked === row.id, editing = picked && keysPanel.editing;
    const node = make('div', 'shortcut');
    node.dataset.id = row.id;
    node.setAttribute('aria-selected', String(picked));
    // A picked row's halves are buttons of their own; the row itself is the button until then.
    if (!picked) {
      node.role = 'button';
      node.tabIndex = 0;
      node.addEventListener('keydown', event => (event.key === 'Enter' || event.key === ' ') && (event.preventDefault(), pickShortcut(row.id)));
    }
    const caps = make(picked ? 'button' : 'span', 'caps');
    if (editing === 'keys') caps.append(make('span', 'recording', '\u2026'));
    else caps.append(...window.vcxKeys.caps(row.keys).map(key => make('kbd', '', key)));
    const action = editing === 'name' ? make('input', 'action') : make(picked ? 'button' : 'span', 'action', row.name);
    if (editing === 'name') {
      action.value = row.name;
      action.spellcheck = false;
      action.setAttribute('aria-label', 'Shortcut name');
      action.addEventListener('blur', () => keysPanel.editing === 'name' && nameShortcut(row.id, action.value));
    }
    for (const half of [caps, action]) if (half.tagName === 'BUTTON') half.type = 'button';
    node.append(caps, action);
    node.addEventListener('click', event => {
      event.stopPropagation();
      if (!picked) pickShortcut(row.id);
      else if (event.target.closest('.caps')) pickShortcut(row.id, 'keys');
      else if (event.target.closest('.action')) pickShortcut(row.id, 'name');
    });
    return node;
  }

  function drawKeys() {
    const panel = $('settings').querySelector('.panel[data-tab="Keys"]');
    const held = panel.contains(document.activeElement) && document.activeElement.closest('.shortcut');
    panel.replaceChildren(...shortcutRows());
    const row = keysPanel.picked ? panel.querySelector(`.shortcut[data-id="${keysPanel.picked}"]`) : held && panel.querySelector(`.shortcut[data-id="${held.dataset.id}"]`);
    const field = row && (row.querySelector('input') || (keysPanel.editing === 'keys' ? row.querySelector('.caps') : row.querySelector('button') || row));
    if (!field) return;
    field.focus();
    if (field.tagName === 'INPUT') field.select();
  }

  // Picks a row, or none; `editing` starts the change of its keys or of its name. While one is changed, every key and
  // press goes through `changeShortcut` first (keys.js).
  function pickShortcut(id, editing = null) {
    const was = keysPanel.picked || keysPanel.editing;
    Object.assign(keysPanel, { picked: id, editing: id && editing, said: '' });
    window.vcxKeys.record(keysPanel.editing ? changeShortcut : null);
    if (sheet.open && (id || was)) drawKeys();
  }

  function nameShortcut(id, name) {
    keysPanel.editing = null;
    window.vcxKeys.change(id, { name: name.trim() });
    pickShortcut(id);
  }

  // False leaves the event to the page; anything else keeps it from every other script.
  function changeShortcut(event) {
    const { picked: id, editing } = keysPanel, row = event.target.closest?.('.shortcut');
    const inside = row && row.dataset.id === id;
    const bare = !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey;
    if (event.type === 'mousedown' && !inside) {
      // A press elsewhere ends the change, a typed name kept, and acts as it would.
      if (editing === 'name') nameShortcut(id, $('settings').querySelector('.shortcut input').value);
      pickShortcut(row ? id : null);
      return false;
    }
    if (editing === 'name') {
      if (event.type !== 'keydown' || !bare || !['Enter', 'Escape'].includes(event.key)) return false;
      if (event.key === 'Enter') nameShortcut(id, $('settings').querySelector('.shortcut input').value);
      else pickShortcut(id);
      return true;
    }
    if (event.type === 'click' && !inside) return false;
    if (event.type === 'keydown' && bare && event.key === 'Escape') return pickShortcut(id), true;
    const keys = event.type === 'keydown' && bare && event.key === 'Backspace' ? '' : window.vcxKeys.recorded(id, event);
    if (keys === null) return true;
    keysPanel.said = keys && window.vcxKeys.refusal(id, keys);
    if (keysPanel.said) return drawKeys(), true;
    window.vcxKeys.change(id, { keys });
    pickShortcut(id);
    return true;
  }

  function drawSettings() {
    const node = $('settings');
    if (!sheet.open) return;
    node.hidden = false;
    // A list being dragged is not redrawn under the pointer; its drop draws it. Nor is a field he is typing in.
    if (node.querySelector('.rank .held, .entry input:focus, .shortcut input:focus, .cap input:focus')) return;
    const signature = JSON.stringify([state.meta, state.settings, state.rows.size, state.login, state.quota]);
    if (signature === sheet.signature) return;
    sheet.signature = signature;
    const content = { Session: sessionSettings, Accounts: accountSettings, Fallback: fallbackSettings, Background: backgroundJobs, Keys: shortcutRows,
      ...Object.fromEntries(CAPABILITY_TITLES.map(title => [title, () => capabilityList(title)])) };
    // The keyboard keeps its place: the redraw replaces the row that had the focus.
    const reachable = () => [...node.querySelectorAll('.panel.on :is(button, input, [tabindex])')], held = reachable().indexOf(document.activeElement);
    for (const panel of node.querySelectorAll('.panel')) panel.replaceChildren(...content[panel.dataset.tab]());
    if (held >= 0) (reachable()[held] || node).focus();
  }

  // Swift `loginStatus`, above the composer as the permission prompt is: the bar dialog (WT-072) with one button.
  function loginPanel() {
    const node = make('section', 'dialog light');
    node.id = 'login';
    node.hidden = true;
    const bar = make('header', 'bar');
    const title = make('div');
    title.append(make('p'));
    const body = make('pre', 'body');
    const foot = make('div', 'foot');
    foot.append(button('ub outline', '', () => {
      // `/login cancel` stops the sign-in under way, `/login dismiss` clears the message (Swift `Commands`).
      command(state.login && state.login.signingIn ? '/login cancel' : '/login dismiss');
      state.login = null;
      drawLogin();
    }));
    node.append(bar, body, foot);
    bar.append(title);
    return node;
  }

  function drawLogin() {
    const node = $('login'), login = state.login;
    node.hidden = !(login && login.text);
    if (node.hidden) return;
    node.querySelector('.bar p').textContent = login.signingIn ? 'Account sign-in' : 'Account status';
    node.querySelector('.body').textContent = login.text;
    node.querySelector('.foot button').textContent = login.signingIn ? 'Cancel' : 'Dismiss';
  }

  function noticeCard(kind, text, message) {
    const card = make('li', kind);
    const symbol = make('span', 'symbol');
    symbol.innerHTML = icon(kind === 'connection' ? 'link' : 'warning');
    const body = make('div', 'message');
    body.append(make('strong', '', text));
    if (message.detail && kind !== 'connection') body.append(make('p', '', message.detail));
    if (message.folder) body.append(make('code', '', message.folder));
    if (message.errors?.length) {
      const errors = make('ul');
      for (const error of message.errors) errors.append(make('li', '', error));
      body.append(errors);
    }
    if (message.retryTemplate) {
      const retry = button('b b-default sm', '', () => {
        retry.disabled = true;
        retry.textContent = 'Retrying…';
        window.composer.flushDraft();
        post({ type: 'retryTemplate' });
      });
      retry.innerHTML = icon('retry') + 'Retry template';
      body.append(retry);
    }
    const dismiss = button('b b-ghost icon sm', '', () => {
      card.remove();
      $('notice').hidden = !$('notice').childElementCount;
    });
    dismiss.ariaLabel = 'Dismiss ' + text;
    dismiss.innerHTML = icon('close');
    card.append(symbol, body, dismiss);
    return card;
  }

  function showNotice(message) {
    const list = $('notice');
    const link = message.type === 'link';
    const kind = link ? 'connection' : message.retryTemplate ? 'template' : 'problem';
    const text = link ? (message.state === 'connected' ? '' : message.detail) : message.text;
    const before = new Map([...list.children].map(c => [c, c.getBoundingClientRect().top]));
    for (const c of before.keys()) {
      if (c.classList.contains(kind) && (kind !== 'problem' || c.querySelector('strong').textContent === text)) c.remove();
    }
    if (!text) {
      if (!link) list.querySelectorAll('.problem').forEach(c => c.remove());
      list.hidden = !list.childElementCount;
      return;
    }
    const card = noticeCard(kind, text, message);
    list.hidden = false;
    list.prepend(card);
    list.scrollTop = 0;
    if (matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    card.animate({ scale: [0.95, 1], opacity: [0, 1] }, NOTICE_SPRING);
    for (const [c, top] of before) if (c.isConnected) c.animate({ translate: [`0 ${top - c.getBoundingClientRect().top}px`, '0 0'] }, NOTICE_SPRING);
  }

  // Swift `updateTitle`: the folder, then the app's name; the core puts it on the window.
  function drawTitle() {
    const folder = (state.meta.cwd || '').split('/').filter(Boolean).pop();
    const title = folder ? `${folder} · Vibe Code X` : 'Vibe Code X';
    document.title = title;
    if (title === shown.title) return;
    shown.title = title;
    post({ type: 'title', text: title });
  }

  function take(message) {
    if (message.type === 'full') {
      // A whole new state shows its words at once; only a change within one swaps in.
      shown.status = '';
      shown.chips.clear();
      state.rows = new Map(message.rows.map(row => [row.id, row]));
      state.order = message.rows.map(row => row.id);
    } else if (message.type === 'patch') {
      for (const row of message.rows || []) {
        if (!state.rows.has(row.id) && !message.order) state.order.push(row.id);
        state.rows.set(row.id, row);
      }
      if (message.order) {
        state.order = message.order.filter(id => state.rows.has(id));
        for (const id of [...state.rows.keys()]) if (!message.order.includes(id)) state.rows.delete(id);
      }
    } else if (message.type === 'link' || message.type === 'notice') showNotice(message);
    else if (message.type === 'progress') state.progress = message.label ? message : null;
    else if (message.type === 'update') state.update = message.words ? message : null;
    else if (message.type === 'tasks') state.tasks = message.entries || [];
    else if (message.type === 'linkedRequests') state.linkedRequests = message.requests;
    else if (message.type === 'agentCounts') state.agentCounts = message.counts;
    else if (message.type === 'tasksScroll') $('tasks').scrollTop = message.top;
    else if (message.type === 'windowKey') keyAt = performance.now();
    else if (message.type === 'quota') {
      state.quota = message.lines || [];
      state.quotaAccount = message.accountId || null;
    }
    else if (message.type === 'settings') state.settings = ordered(message);
    else if (message.type === 'shortcuts') window.vcxKeys.take(message.shortcuts);
    // A typed /settings: the core asks the page to open the sheet (Swift `showingSettings`).
    else if (message.type === 'openSettings' && !sheet.open) openSettings();
    else if (message.type === 'login') {
      state.login = message.text ? message : null;
      // A sign-in that ended may have added an account.
      if (sheet.open) post({ type: 'settings' });
    }
    if (message.meta) {
      // A reconnection may have moved the window to another account, which the sheet names.
      if (sheet.open && message.meta.ready && !state.meta.ready) post({ type: 'settings' });
      state.meta = message.meta;
    }
    if (![...(state.meta.requests || []), ...(state.linkedRequests || [])].some(request => request.id === answering)) answering = null;
  }

  function draw() {
    tick();
    drawStatus();
    askDebateQuota();
    drawBar();
    drawPermission();
    drawTasks();
    drawTitle();
    drawSession();
    drawSettings();
    drawLogin();
    if (popover) drawPopover();
    if (!state.update) showUpdateWords(false);
  }

  // What the chrome shows, for a windowless check to read.
  function dump() {
    const text = id => ($(id) && !$(id).hidden ? $(id).textContent : null);
    const bar = [...$('chips').querySelectorAll('[data-chip]:not([data-ghost])')].map(node => ({ kind: node.dataset.chip, text: node.textContent, color: node.style.getPropertyValue('--tint') }));
    const card = $('permission');
    const cards = [...$('tasks').querySelectorAll('.card:not([data-ghost])')];
    return {
      status: text('status-text'), tone: $('status').dataset.tone, doing: text('status-doing'), actions: text('status-actions'), elapsed: text('status-elapsed'), note: text('status-note'),
      chips: bar, title: document.title, notice: [...$('notice').children].map(c => c.textContent).join(' ') || null, popover: popover && { kind: popover, text: $('popover').innerText },
      permission: card.hidden ? null : { request: card.dataset.request, text: card.innerText, disabled: [...card.querySelectorAll('button')].filter(node => node.disabled).map(node => node.dataset.decision) },
      tasks: cards.map(node => ({ text: node.textContent, state: node.dataset.state, current: node.hasAttribute('aria-current') })),
      groups: [...$('tasks').querySelectorAll('.bar-head:not([data-ghost])')].map(node => node.textContent),
      capabilities: [...$('settings').querySelectorAll('.card[data-count]')].map(node => ({ title: node.dataset.card, count: Number(node.dataset.count), open: sheet.open && sheet.tab === node.dataset.card })),
      capability: sheet.open && CAPABILITY_TITLES.includes(sheet.tab) ? (panel => ({
        title: sheet.tab,
        rows: [...panel.querySelectorAll('.item:not([hidden])')].map(node => node.innerText.trim().split('\n').filter(Boolean)),
        none: panel.querySelector('.none').hidden ? null : panel.querySelector('.none').textContent,
      }))($('settings').querySelector('.panel.on')) : null,
      settings: sheet.open ? {
        tab: sheet.tab,
        parts: [...$('settings').querySelectorAll('.panel.on .band')].map(node => node.innerText.trim().split('\n').filter(Boolean)),
        rows: [...$('settings').querySelectorAll('.panel.on .part-body > *')].map(node => node.innerText.trim().split('\n').filter(Boolean)),
        pressed: [...$('settings').querySelectorAll('.panel.on .choice[aria-pressed=true]')].map(node => node.textContent),
        fields: [...$('settings').querySelectorAll('.panel.on .entry input')].map(node => node.value || node.placeholder),
      } : null,
      login: text('login') && { title: $('login').querySelector('.bar p').textContent, text: $('login').querySelector('.body').textContent, button: $('login').querySelector('.foot button').textContent },
      sessionID: { label: [...$('session-id').querySelectorAll('b:not([hidden])')].map(node => node.textContent).join(''), disabled: $('session-id').disabled },
    };
  }

  function close(event) {
    if (!popover || event.target.closest('#popover')) return;
    popover = null;
    drawPopover();
  }

  place();
  const inner = window.vcx.receive;
  window.vcx.receive = message => {
    take(message);
    inner(message);
    draw();
  };
  document.addEventListener('click', close);
  document.addEventListener('click', () => keysPanel.picked && pickShortcut(null));
  // Another window changed a shortcut, or this one did: the panel shows it, a name being typed left alone.
  document.addEventListener('vcx:keys', () => sheet.open && keysPanel.editing !== 'name' && drawKeys());
  // The click that brings the window forward reaches the page (Rust `front`): it acts on the side panel, so a task
  // card answers at once, and anywhere else it only brings the window forward. It is the one press older than the
  // news of the window coming forward.
  for (const kind of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) {
    addEventListener(kind, event => {
      if (kind === 'pointerdown') forwardOnly = event.timeStamp <= keyAt && !event.target.closest?.('aside');
      // A click from the keyboard (no press count) follows no press.
      if (!forwardOnly || (kind === 'click' && !event.detail)) return;
      event.preventDefault();
      event.stopImmediatePropagation();
    }, true);
  }
  // Swift `HoverPress`: a pressed button shrinks by a few points whatever its width.
  document.addEventListener('pointerdown', event => {
    const node = event.target.closest?.('.react');
    if (node) node.style.setProperty('--press', String(Math.max(PRESS_SCALE_MIN, 1 - PRESS_SHRINK_PX / Math.max(node.offsetWidth, 1))));
  }, true);
  document.addEventListener('vcx:sent', () => showNotice({ type: 'notice', text: '' }));
  document.addEventListener('keydown', event => {
    if (window.vcxKeys.is(event, 'settings')) {
      event.preventDefault();
      return sheet.open ? closeSettings() : openSettings();
    }
    if (!window.vcxKeys.is(event, 'close') || !(popover || sheet.open)) return;
    if (sheet.ask) return sheet.ask();
    event.preventDefault();
    event.stopPropagation();
    if (sheet.open) closeSettings();
    else {
      popover = null;
      drawPopover();
    }
  }, true);
  window.vcxChrome = { dump, setClock: next => { clock = next; drawStatus(); } };
  draw();
})();

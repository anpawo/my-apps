'use strict';
// A draft for a person (```draft Title to="Name" via=teams), after Eliot Gourdoux's jarvis-terminal `redaction.js`:
// the block's text is edited in place, a newer block of the same title is a new version (the older ones go), and his
// edits ride along with his next message in <draft-edits>. Send posts it through Beeper (outbox.rs),
// the Watch tick has the checker wait for the answer, the Close tick closes the window once it left. The ticks used
// for a person come back on the next draft to them. Any text he will paste is a draft; one no channel sends (a mail,
// a ticket) keeps only Copy. A draft the agent marks send=now goes without his click, once its chat is found, with
// the fence's watch= and close= over his ticks. The chat is looked up as the block appears and its name shown;
// Send stays off until exactly one chat fits, then posts to that chat's id. The layout is Eliot's: who and the buttons
// on top, the text in its own box, nothing under it.
(() => {
  const NETS = {
    whatsapp: '<svg class="logo" viewBox="-3 -3 30 30"><rect x="-3" y="-3" width="30" height="30" rx="7" fill="#25D366"/><path fill="#fff" d="M17.472 14.382c-.297-.149-1.758-.867-2.03-.967-.273-.099-.471-.148-.67.15-.197.297-.767.966-.94 1.164-.173.199-.347.223-.644.075-.297-.15-1.255-.463-2.39-1.475-.883-.788-1.48-1.761-1.653-2.059-.173-.297-.018-.458.13-.606.134-.133.298-.347.446-.52.149-.174.198-.298.298-.497.099-.198.05-.371-.025-.52-.075-.149-.669-1.612-.916-2.207-.242-.579-.487-.5-.669-.51-.173-.008-.371-.01-.57-.01-.198 0-.52.074-.792.372-.272.297-1.04 1.016-1.04 2.479 0 1.462 1.065 2.875 1.213 3.074.149.198 2.096 3.2 5.077 4.487.709.306 1.262.489 1.694.625.712.227 1.36.195 1.871.118.571-.085 1.758-.719 2.006-1.413.248-.694.248-1.289.173-1.413-.074-.124-.272-.198-.57-.347m-5.421 7.403h-.004a9.87 9.87 0 01-5.031-1.378l-.361-.214-3.741.982.998-3.648-.235-.374a9.86 9.86 0 01-1.51-5.26c.001-5.45 4.436-9.884 9.888-9.884 2.64 0 5.122 1.03 6.988 2.898a9.825 9.825 0 012.893 6.994c-.003 5.450-4.437 9.884-9.885 9.884m8.413-18.297A11.815 11.815 0 0012.05 0C5.495 0 .16 5.335.157 11.892c0 2.096.547 4.142 1.588 5.945L.057 24l6.305-1.654a11.882 11.882 0 005.683 1.448h.005c6.554 0 11.89-5.335 11.893-11.893a11.821 11.821 0 00-3.48-8.413Z"/></svg>',
    instagram: '<svg class="logo" viewBox="-3 -3 30 30"><rect x="-3" y="-3" width="30" height="30" rx="7" fill="#d6249f"/><path fill="#fff" d="M7.0301.084c-1.2768.0602-2.1487.264-2.911.5634-.7888.3075-1.4575.72-2.1228 1.3877-.6652.6677-1.075 1.3368-1.3802 2.127-.2954.7638-.4956 1.6365-.552 2.914-.0564 1.2775-.0689 1.6882-.0626 4.947.0062 3.2586.0206 3.6671.0825 4.9473.061 1.2765.264 2.1482.5635 2.9107.308.7889.72 1.4573 1.388 2.1228.6679.6655 1.3365 1.0743 2.1285 1.38.7632.295 1.6361.4961 2.9134.552 1.2773.056 1.6884.069 4.9462.0627 3.2578-.0062 3.668-.0207 4.9478-.0814 1.28-.0607 2.147-.2652 2.9098-.5633.7889-.3086 1.4578-.72 2.1228-1.3881.665-.6682 1.0745-1.3378 1.3795-2.1284.2957-.7632.4966-1.636.552-2.9124.056-1.2809.0692-1.6898.063-4.948-.0063-3.2583-.021-3.6668-.0817-4.9465-.0607-1.2797-.264-2.1487-.5633-2.9117-.3084-.7889-.72-1.4568-1.3876-2.1228C21.2982 1.33 20.628.9208 19.8378.6165 19.074.321 18.2017.1197 16.9244.0645 15.6471.0093 15.236-.005 11.977.0014 8.718.0076 8.31.0215 7.0301.0839m.1402 21.6932c-1.17-.0509-1.8053-.2453-2.2287-.408-.5606-.216-.96-.4771-1.3819-.895-.422-.4178-.6811-.8186-.9-1.378-.1644-.4234-.3624-1.058-.4171-2.228-.0595-1.2645-.072-1.6442-.079-4.848-.007-3.2037.0053-3.583.0607-4.848.05-1.169.2456-1.805.408-2.2282.216-.5613.4762-.96.895-1.3816.4188-.4217.8184-.6814 1.3783-.9003.423-.1651 1.0575-.3614 2.227-.4171 1.2655-.06 1.6447-.072 4.848-.079 3.2033-.007 3.5835.005 4.8495.0608 1.169.0508 1.8053.2445 2.228.408.5608.216.96.4754 1.3816.895.4217.4194.6816.8176.9005 1.3787.1653.4217.3617 1.056.4169 2.2263.0602 1.2655.0739 1.645.0796 4.848.0058 3.203-.0055 3.5834-.061 4.848-.051 1.17-.245 1.8055-.408 2.2294-.216.5604-.4763.96-.8954 1.3814-.419.4215-.8181.6811-1.3783.9-.4224.1649-1.0577.3617-2.2262.4174-1.2656.0595-1.6448.072-4.8493.079-3.2045.007-3.5825-.006-4.848-.0608M16.953 5.5864A1.44 1.44 0 1 0 18.39 4.144a1.44 1.44 0 0 0-1.437 1.4424M5.8385 12.012c.0067 3.4032 2.7706 6.1557 6.173 6.1493 3.4026-.0065 6.157-2.7701 6.1506-6.1733-.0065-3.4032-2.771-6.1565-6.174-6.1498-3.403.0067-6.156 2.771-6.1496 6.1738M8 12.0077a4 4 0 1 1 4.008 3.9921A3.9996 3.9996 0 0 1 8 12.0077"/></svg>',
    discord: '<svg class="logo" viewBox="-3 -3 30 30"><rect x="-3" y="-3" width="30" height="30" rx="7" fill="#5865F2"/><path fill="#fff" d="M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z"/></svg>',
    sms: '<svg class="logo" viewBox="-3 -3 30 30"><rect x="-3" y="-3" width="30" height="30" rx="7" fill="#fff"/><path fill="#1A73E8" d="M12 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0zM4.911 7.089h11.456a2.197 2.197 0 0 1 2.165 2.19v5.863a2.213 2.213 0 0 1-2.177 2.178H8.04c-1.174 0-2.04-.99-2.04-2.178v-4.639L4.503 7.905c-.31-.42-.05-.816.408-.816zm3.415 2.19c-.347 0-.68.21-.68.544 0 .334.333.544.68.544h7.905c.346 0 .68-.21.68-.544 0-.334-.334-.545-.68-.545zm0 2.177c-.347 0-.68.21-.68.544 0 .334.333.544.68.544h7.905c.346 0 .68-.21.68-.544 0-.334-.334-.544-.68-.544zm-.013 2.19c-.346 0-.68.21-.68.544 0 .334.334.544.68.544h5.728c.347 0 .68-.21.68-.544 0-.334-.333-.545-.68-.545z"/></svg>',
    telegram: '<svg class="logo" viewBox="-3 -3 30 30"><rect x="-3" y="-3" width="30" height="30" rx="7" fill="#fff"/><path fill="#26A5E4" d="M11.944 0A12 12 0 0 0 0 12a12 12 0 0 0 12 12 12 12 0 0 0 12-12A12 12 0 0 0 12 0a12 12 0 0 0-.056 0zm4.962 7.224c.1-.002.321.023.465.14a.506.506 0 0 1 .171.325c.016.093.036.306.02.472-.18 1.898-.962 6.502-1.36 8.627-.168.9-.499 1.201-.82 1.23-.696.065-1.225-.46-1.9-.902-1.056-.693-1.653-1.124-2.678-1.8-1.185-.78-.417-1.21.258-1.91.177-.184 3.247-2.977 3.307-3.23.007-.032.014-.15-.056-.212s-.174-.041-.249-.024c-.106.024-1.793 1.14-5.061 3.345-.48.33-.913.49-1.302.48-.428-.008-1.252-.241-1.865-.44-.752-.245-1.349-.374-1.297-.789.027-.216.325-.437.893-.663 3.498-1.524 5.83-2.529 6.998-3.014 3.332-1.386 4.025-1.627 4.476-1.635z"/></svg>',
    teams: '<img class="logo" src="nets/teams.png" alt="">',
    matrix: '<img class="logo" src="nets/element.png" alt="">',
    gmail: '<svg class="logo" viewBox="0 0 24 24"><rect width="24" height="24" rx="5" fill="#fff"/><path fill="#4285F4" d="M4 18h3v-7.3L3 8v8.5C3 17.3 3.7 18 4 18z"/><path fill="#34A853" d="M17 18h3c.3 0 1-.7 1-1.5V8l-4 2.7z"/><path fill="#FBBC04" d="M17 6.5v4.2L21 8V6.9c0-1.6-1.8-2.5-3-1.5z"/><path fill="#EA4335" d="M7 10.7V6.5l5 3.7 5-3.7v4.2l-5 3.7z"/><path fill="#C5221F" d="M3 6.9V8l4 2.7V6.5L6 5.4C4.8 4.4 3 5.3 3 6.9z"/></svg>',
    outlook: '<svg class="logo" viewBox="0 0 24 24"><rect width="24" height="24" rx="5" fill="#0F6CBD"/><ellipse cx="12" cy="12" rx="4.2" ry="5" fill="none" stroke="#fff" stroke-width="2.2"/></svg>',
  };
  NETS.mail = NETS.gmail;
  NETS.mo = NETS.outlook;
  const LABELS = { gmail: 'Gmail', mail: 'Gmail', outlook: 'Outlook', mo: 'mo@', teams: 'Teams', whatsapp: 'WhatsApp', matrix: 'Matrix', instagram: 'Instagram', discord: 'Discord', linkedin: 'LinkedIn', sms: 'SMS', telegram: 'Telegram', signal: 'Signal', slack: 'Slack' };
  const MAILS = ['gmail', 'mail', 'outlook', 'mo'];
  const SEND = '<svg class="paper" viewBox="0 0 24 24"><path d="M22 2 11 13M22 2l-7 20-4-9-9-4z"/></svg>';
  const TICK = '<svg viewBox="0 0 24 24"><path d="M20 6 9 17l-5-5"/></svg>';
  const DEFAULT_TICKS = { watch: true, close: false };
  // A joined draft is a text, not a file.
  const ATTACHED_CHARS = 20000;

  const docs = new Map();
  const blocks = new WeakMap();
  const chosen = new Map();
  let ticks = {};
  let sent = {};
  let told = [];
  let meta = {};
  let asked = false;
  let stateIn = false;
  let closing = false;
  const sending = new Set();
  const failures = new Map();
  // A lookup (lookupOf) → the core's draftResolved answer, null while it is looked up.
  const resolved = new Map();

  const post = message => window.vcx?.post(message);
  const keyOf = title => title.toLowerCase().normalize('NFD').replace(/[̀-ͯ]/g, '').replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'draft';
  const latest = doc => doc.versions[doc.versions.length - 1] ?? '';
  const sentKey = (doc, text) => `${doc.key}\n${text}`;
  // The transcript keeps the agent's original text after a send with edits.
  function rememberSent(key, receipt) {
    sent[key] = receipt;
    if (receipt.originalKey) sent[receipt.originalKey] = { ...receipt, edited: key.slice(key.indexOf('\n') + 1) };
  }
  const personOf = block => `${(block.via || '').toLowerCase()}:${(block.chat || block.to || '').toLowerCase()}`;
  // What a lookup depends on: a mail's subject, box and thread too.
  const lookupOf = block => [personOf(block), block.from, block.subject, block.reply, ...(block.cc ? [block.cc] : [])].join('\n');
  const originalKey = block => JSON.stringify([lookupOf(block), block.doc.key, block.original]);

  function make(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  // ---- Versions and edits, as Eliot's `etat`: 'agent' (nothing changed), 'edited', or 'conflict' (the agent wrote a
  // newer version while his edits had not left yet) ----
  function doc(title) {
    const key = keyOf(title);
    if (!docs.has(key)) docs.set(key, { key, title, versions: [], mine: null, base: null, told: null, kept: null });
    return docs.get(key);
  }
  function forget(doc) { Object.assign(doc, { mine: null, base: null, told: null, kept: null }); }
  function stateOf(doc) {
    if (doc.mine === null || doc.mine === latest(doc)) return 'agent';
    if (doc.base === latest(doc) || !doc.versions.includes(doc.base)) return 'edited';
    if (doc.told === doc.mine) { forget(doc); return 'agent'; }
    return doc.kept === latest(doc) ? 'edited' : 'conflict';
  }
  const current = doc => stateOf(doc) === 'agent' ? latest(doc) : doc.mine;
  const untold = doc => stateOf(doc) === 'edited' && doc.mine !== doc.told;

  function time(ms) { return new Date(ms).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit', hour12: false }); }

  // ---- The block ----
  function tick(name, label) {
    const button = make('button', `draft-tick ${name}`);
    button.type = 'button';
    button.innerHTML = `<span class="box">${TICK}</span><span>${label}</span>`;
    button.addEventListener('click', () => {
      const figure = button.closest('figure.draft');
      const block = blocks.get(figure);
      const now = { ...ticksOf(block), [name]: !ticksOf(block)[name] };
      chosen.set(personOf(block), now);
      refreshAll();
    });
    return button;
  }
  function ticksOf(block) { return chosen.get(personOf(block)) || ticks[personOf(block)] || DEFAULT_TICKS; }

  function build(figure) {
    const code = figure.querySelector('pre code');
    const caption = figure.querySelector('figcaption');
    const copy = caption?.querySelector('button.copy');
    if (!code || !copy) return null;
    const { title, to = '', cc = '', via = '', chat = '', subject = '', from = '', reply = '', send: when = '', watch = '', close = '' } = figure.dataset;
    const block = { figure, code, title, to, cc, via: via.toLowerCase(), chat, subject, from, reply, original: code.textContent, doc: doc(title),
      auto: when.toLowerCase() === 'now', fence: { watch, close } };
    const net = block.via;
    const chip = make('span', 'draft-to');
    chip.innerHTML = `${NETS[net] || ''}<span class="name"></span>`;
    chip.hidden = !to && !chat;
    const mention = make('span', 'draft-mention');
    mention.setAttribute('role', 'status');
    const send = make('button', 'draft-send');
    send.type = 'button';
    send.innerHTML = `<span class="app">${SEND}</span><span class="send-label">Send</span>`;
    send.addEventListener('click', () => sendDraft(block));
    caption.querySelector('.language').after(chip, mention, make('span', 'draft-space'));
    copy.append(make('span', 'copy-label', 'Copy'));
    const closeButton = button('Close', () => { closing = true; closeWhenIdle(); }, 'draft-close');
    closeButton.title = 'Close this window when the agent is idle';
    copy.before(tick('watch', 'Watch'), tick('close', 'Close'), closeButton);
    copy.after(send);
    const conflict = make('div', 'draft-conflict');
    conflict.append(make('span', '', 'The agent wrote a new version while you edited yours.'), button('See theirs', () => { forget(block.doc); refreshAll(); }),
      button('Keep mine', () => { block.doc.kept = latest(block.doc); block.doc.told = null; refreshAll(); }, 'primary'));
    figure.querySelector('pre').before(conflict);
    code.spellcheck = true;
    code.addEventListener('input', () => edited(block));
    Object.assign(block, { send, chip, mention, conflict, closeButton });
    return block;
  }

  function button(label, action, kind = '') {
    const node = make('button', `draft-button ${kind}`, label);
    node.type = 'button';
    node.addEventListener('click', action);
    return node;
  }

  function edited(block) {
    const doc = block.doc;
    const text = block.code.innerText.replace(/\r/g, '').replace(/\n$/, '');
    if (doc.mine === null || stateOf(doc) === 'agent') doc.base = latest(doc);
    doc.mine = text;
    if (text === latest(doc)) forget(doc);
    refreshAll(block);
  }

  // Draws a block from the memory. The text of a sheet he is typing in is never rewritten under his fingers.
  function refresh(block) {
    const doc = block.doc;
    const older = latest(doc) !== block.original;
    const state = older ? 'agent' : stateOf(doc);
    const body = older ? block.original : current(doc);
    const left = sent[originalKey(block)] || sent[sentKey(doc, body)] || (older ? null : sent[sentKey(doc, latest(doc))]);
    const text = left?.edited ?? body;
    const busy = sending.has(block);
    const editable = !older && !left && !busy;
    // Set only on a change: WebKit drops the caret when the attribute is written again.
    const mode = editable ? 'plaintext-only' : 'false';
    if (block.code.contentEditable !== mode) block.code.contentEditable = mode;
    block.code.setAttribute('role', 'textbox');
    block.code.setAttribute('aria-label', older ? 'Previous version of the draft' : left ? 'Sent message' : busy ? 'Sending message' : 'Draft text, editable');
    if (document.activeElement !== block.code && block.code.innerText.replace(/\n$/, '') !== text) block.code.textContent = text;
    const figure = block.figure;
    figure.classList.toggle('older', older);
    figure.classList.toggle('edited', state !== 'agent' && !left);
    const found = resolved.get(lookupOf(block));
    const sendable = Boolean(block.to || block.chat) && found?.sendable !== false;
    block.chip.querySelector('.name').textContent = found?.ok ? found.title : (block.to || block.chat);
    const failure = failures.get(block) || (sendable && found?.error);
    const status = left ? `Sent ${time(left.at)}` : sendable && !busy && (stateIn || failure) ? 'Not sent' : '';
    const error = left ? left.watchError : failure;
    block.mention.textContent = error ? `${status} · ${error.replace(/^Not sent: /, '')}` : status;
    block.mention.classList.toggle('failed', Boolean(error));
    block.closeButton.hidden = older || !left;
    block.conflict.hidden = older || Boolean(left) || state !== 'conflict';
    const shown = left ? { watch: left.watched } : busy && block.sentAuto ? autoTicks(block) : ticksOf(block);
    for (const name of ['watch', 'close']) {
      const node = figure.querySelector(`.draft-tick.${name}`);
      node.classList.toggle('on', Boolean(shown[name]));
      node.setAttribute('aria-pressed', String(Boolean(shown[name])));
      node.hidden = older || (left ? name === 'close' : !sendable);
      node.disabled = Boolean(left);
    }
    block.send.hidden = older || Boolean(left) || !sendable;
    block.send.disabled = busy || state === 'conflict' || !found?.ok;
    const app = MAILS.includes(block.via) ? ` from ${LABELS[block.via]}` : `${LABELS[block.via] ? ` on ${LABELS[block.via]}` : ''} through Beeper`;
    block.send.title = found && !found.ok ? found.error : `Send to ${block.chip.querySelector('.name').textContent}${app}`;
    block.send.querySelector('.send-label').textContent = busy ? 'Sending…' : 'Send';
  }

  function refreshAll(except) {
    for (const figure of document.querySelectorAll('#rows figure.code.draft')) {
      const block = blocks.get(figure);
      if (block && block !== except) refresh(block);
    }
    if (except) refresh(except);
  }

  // ---- Send ----
  // The fence's watch=yes|no and close=yes|no, over his ticks for that person.
  function autoTicks(block) {
    const shown = { ...ticksOf(block) };
    for (const name of ['watch', 'close']) if (/^(yes|no)$/i.test(block.fence[name])) shown[name] = block.fence[name].toLowerCase() === 'yes';
    return shown;
  }

  function sendAuto() {
    if (!stateIn) return;
    for (const figure of document.querySelectorAll('#rows figure.code.draft')) {
      const block = blocks.get(figure);
      if (!block?.auto || block.autoTried || latest(block.doc) !== block.original || sent[sentKey(block.doc, block.original)] || sent[originalKey(block)]) continue;
      if (!resolved.get(lookupOf(block))?.ok) continue;
      block.autoTried = true;
      sendDraft(block, true);
    }
  }

  function sendDraft(block, auto = false) {
    const doc = block.doc;
    const found = resolved.get(lookupOf(block));
    if (sending.has(block) || stateOf(doc) === 'conflict' || !found?.ok) return;
    const text = current(doc);
    const shown = auto ? autoTicks(block) : ticksOf(block);
    block.sentAuto = auto;
    sending.add(block);
    failures.delete(block);
    block.sendKey = sentKey(doc, text);
    block.originalKey = text === block.original ? undefined : originalKey(block);
    refresh(block);
    post({ type: 'draftSend', id: block.sendKey, key: block.sendKey, person: personOf(block), text, title: block.title, to: block.to, via: block.via, chat: found.chat, subject: block.subject, from: block.from, reply: block.reply, cc: block.cc,
      originalKey: block.originalKey, watch: Boolean(shown.watch), close: Boolean(shown.close), auto, session: meta.threadID || '', cwd: meta.cwd || '' });
  }

  function arrived(message) {
    const block = [...document.querySelectorAll('#rows figure.code.draft')].map(figure => blocks.get(figure)).find(block => block?.sendKey === message.id);
    const person = block ? personOf(block) : null;
    if (block) sending.delete(block);
    if (!message.ok) {
      if (block) failures.set(block, message.error || 'Not sent.');
      return refreshAll();
    }
    rememberSent(message.key, { originalKey: block?.originalKey, at: message.at, chat: message.chat, network: message.network, watched: message.watched, watchError: message.watchError });
    if (block) {
      const shown = block.sentAuto ? autoTicks(block) : ticksOf(block);
      if (!block.sentAuto) ticks[person] = { watch: Boolean(shown.watch), close: Boolean(shown.close) };
      chosen.delete(person);
      forget(block.doc);
      told.push({ title: block.title, to: message.chat || block.to, network: LABELS[message.network] || message.network, at: message.at, watched: message.watched });
      if (shown.close) closing = true;
    }
    refreshAll();
    closeWhenIdle();
  }

  // The Close tick: the window closes once the agent's turn is over, as `vcx --close` does for a session's own.
  function closeWhenIdle() {
    if (closing && !meta.busy) {
      closing = false;
      post({ type: 'command', text: '/quit' });
    }
  }

  // ---- What his next message carries ----
  function attach(prompt) {
    if (prompt.startsWith('/')) return prompt;
    const edits = [...docs.values()].filter(untold);
    const parts = [];
    if (edits.length) {
      parts.push(`<draft-edits>\nI edited these drafts myself. My version is the reference now.\n${edits.map(doc =>
        `<draft title="${doc.title.replace(/"/g, '&quot;')}">\n${doc.mine.slice(0, ATTACHED_CHARS)}\n</draft>`).join('\n')}\n</draft-edits>`);
      for (const doc of edits) doc.told = doc.mine;
    }
    if (told.length) {
      parts.push(`<draft-sent>${told.map(left => `"${left.title}" sent to ${left.to}${left.network ? ` on ${left.network}` : ''} at ${time(left.at)}${left.watched ? ', answer watched by the checker' : ''}`).join('; ')}</draft-sent>`);
      told = [];
    }
    if (edits.length) queueMicrotask(refreshAll);
    return [...parts, prompt].filter(Boolean).join('\n\n');
  }

  // ---- Wiring ----
  function decorate() {
    const added = [];
    for (const figure of document.querySelectorAll('#rows figure.code.draft')) {
      if (blocks.has(figure)) continue;
      const block = build(figure);
      if (!block) continue;
      blocks.set(figure, block);
      if (!block.doc.versions.includes(block.original)) block.doc.versions.push(block.original);
      added.push(block);
    }
    if (!added.length) return;
    if (!asked) {
      asked = true;
      post({ type: 'draftState' });
    }
    for (const block of added) {
      const lookup = lookupOf(block);
      if (resolved.has(lookup) || !(block.to || block.chat)) continue;
      resolved.set(lookup, null);
      post({ type: 'draftResolve', id: lookup, to: block.to, via: block.via, chat: block.chat, subject: block.subject, from: block.from, reply: block.reply, cc: block.cc });
    }
    refreshAll();
    sendAuto();
  }

  function receive(message) {
    if (message.type === 'full' && message.meta) meta = { ...message.meta };
    else if (message.meta) meta = { ...meta, ...message.meta };
    if (message.type === 'draftState') {
      ticks = message.ticks || {};
      for (const [key, receipt] of Object.entries(message.sent || {})) if (!sent[key]) rememberSent(key, receipt);
      stateIn = true;
      refreshAll();
      sendAuto();
    } else if (message.type === 'draftResolved') {
      resolved.set(message.id, message);
      refreshAll();
      sendAuto();
    } else if (message.type === 'draftSent') arrived(message);
    closeWhenIdle();
  }

  const rows = document.getElementById('rows');
  if (rows) new MutationObserver(decorate).observe(rows, { childList: true, subtree: true });
  decorate();

  window.vcxDrafts = { attach, receive, get docs() { return docs } };
})();

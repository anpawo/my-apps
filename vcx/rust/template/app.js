'use strict';
(() => {
  const CONTRACT = 1;
  // New content keeps the view pinned to the end only when the reader was already this close to it.
  const PINNED_DISTANCE_PX = 48;
  // A scroll this soon after the reader's wheel, scroll key or the page moving the view for him is his: only such a
  // scroll away from the end stops the following; one the page makes (a fold, a picture loading) never does.
  const READER_SCROLL_MS = 600;
  const SCROLL_KEYS = new Set(['PageUp', 'PageDown', 'ArrowUp', 'ArrowDown', 'Home', 'End', ' ']);
  // How long a code block's copy button shows its check mark, as in the Swift `CodeBlock`.
  const COPIED_MS = 5000;
  // Swift's tables: a column too wide for the room shares it with the other long ones, never narrower than this.
  const TABLE_COLUMN_FLOOR_PX = 320;
  // Swift's folds: the work block opens and shuts in 0.28 s, an action in 0.25 s; left while scrolled inside, the
  // transcript rises to the block's header in 0.3 s before it shuts.
  const WORK_GLIDE_MS = 280;
  const ACTION_GLIDE_MS = 250;
  const REVEAL_MS = 300;
  // A work block the reader opens keeps its place and grows down: the end is not followed until its glide is over.
  const GROW_DOWN_MS = WORK_GLIDE_MS + 100;
  const GLIDE_EASING = 'cubic-bezier(0.4, 0, 0.2, 1)';
  const reducedMotion = matchMedia('(prefers-reduced-motion: reduce)');

  const $ = id => document.getElementById(id);
  // Every message also goes out as a DOM event, which a windowless test listens to: window.ipc cannot be wrapped.
  const post = message => {
    document.dispatchEvent(new CustomEvent('vcx:post', { detail: message }));
    window.ipc.postMessage(JSON.stringify(message));
  };
  const transcript = $('transcript');
  const list = $('rows');
  const rows = new Map();
  const SESSION_ID = /\b[\da-f]{8}(?:-(?:[\da-f]{4}-){3}[\da-f]{12})?\b/gi;
  let sessionIds = new Map();
  const unfolded = new Set();
  // The Swift `/details`: every work block and action shown open until `/focus` folds them again.
  let detailsOn = false;
  // `sent`: a message just left the composer and its row is not drawn yet; `atEnd`: the reader is at the transcript's end.
  let sent = false;
  // Where the transcript ends, from the rows' own box: its scrollHeight also counts a bubble still gliding in from the
  // composer (composer.js), whose transform reaches below the rows, and scrolling there flung the bubble off the top.
  const endTop = () => {
    const box = list.getBoundingClientRect(), view = transcript.getBoundingClientRect();
    return Math.max(0, box.bottom - view.top + transcript.scrollTop + parseFloat(getComputedStyle(transcript).paddingBottom) - transcript.clientHeight);
  };
  // Whether the transcript follows its end: true until the reader scrolls away from it, whatever the page measures in
  // a window that is hidden or covered and draws no frames, where nothing re-pins between two patches.
  let atEnd = true;
  // A sent message's way to the new end: where the view stands meanwhile, on the clock of the message's flight.
  let drift = null;
  let readerAt = -Infinity, held = false, unpinnedUntil = 0;
  const reader = () => held || performance.now() - readerAt < READER_SCROLL_MS;
  // A transcript that shrank under the reader (a fold closed, a thread redrawn shorter) clamps its scroll without
  // always firing `scroll`: the end is checked again there too, or Back to latest stays up with nothing below.
  const reachedEnd = () => {
    const near = endTop() - transcript.scrollTop < PINNED_DISTANCE_PX;
    if (near && performance.now() >= unpinnedUntil) atEnd = true;
    return near;
  };
  const DETAILED = /^(work|action)\b/;
  let meta = {};
  // Only the sections near the view are drawn, as rows cost the window's WebKit process memory (a session reaches
  // 1,700 rows and megabytes of tool output): those within this many screens of the view are drawn, and a drawn one
  // stays until it is this many screens away, so a small scroll back and forth draws nothing again.
  const DRAW_SCREENS = 1;
  const KEEP_SCREENS = 2;
  // A transcript not laid out yet counts as this tall, so the end is still drawn.
  const MIN_SCREEN_PX = 600;
  // Drawing a section can show that its neighbours were guessed wrong: the window is measured again at most this often.
  const SLIDE_PASSES = 6;
  // A section never drawn holds a height guessed from its text, so the scroll bar stays close to the truth.
  const GUESS_ROW_PX = 52;
  const GUESS_LINE_PX = 22;
  const GUESS_LINE_CHARACTERS = 95;
  // About this share of an answer's HTML is its text, the rest its tags.
  const GUESS_HTML_TEXT_SHARE = 0.6;

  function make(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  // A fold remembers that the reader opened it, so a redraw of its row does not close it. `opened` is where it is
  // going: a fold shutting stays open until its glide ends. One shared listener per event, its key read from here.
  const foldKeys = new WeakMap();

  function rememberFold(event) {
    const details = event.currentTarget;
    const key = foldKeys.get(details);
    if (details.open) openBody(details);
    if (!details.classList.contains('gliding')) details.classList.toggle('opened', details.open);
    if (details.classList.contains('opened')) unfolded.add(key);
    else unfolded.delete(key);
  }

  function clickFold(event) {
    const details = event.currentTarget.parentElement;
    event.preventDefault();
    // Opened by the hover, a click keeps the work block open instead of shutting it.
    if (details.dataset.hovered === 'true') return void delete details.dataset.hovered;
    const opening = !details.classList.contains('opened');
    if (opening) growDown();
    glide(details, opening);
  }

  function bindFold(details, key, className) {
    details.open = unfolded.has(key) || (detailsOn && DETAILED.test(className));
    if (details.open) details.classList.add('opened');
    foldKeys.set(details, key);
    details.addEventListener('toggle', rememberFold);
    details.firstElementChild.addEventListener('click', clickFold);
    return details;
  }

  function fold(key, className, ...title) {
    const details = make('details', className);
    const summary = make('summary');
    summary.append(...title);
    details.append(summary);
    return bindFold(details, key, className);
  }

  // Followed at its end, the transcript would keep the end in place and push an opening fold's first steps up out of view.
  function growDown() {
    atEnd = false;
    unpinnedUntil = performance.now() + GROW_DOWN_MS;
  }

  // Opens or shuts a fold smoothly, its height and its content's opacity on one clock, as Swift's `.smooth`.
  function glide(details, open, done) {
    const ms = details.classList.contains('work') ? WORK_GLIDE_MS : ACTION_GLIDE_MS;
    if (open) openBody(details);
    details.classList.toggle('opened', open);
    if (reducedMotion.matches || !details.isConnected) {
      details.open = open;
      if (done) done();
      return;
    }
    const from = details.getBoundingClientRect().height;
    details.getAnimations().forEach(motion => motion.cancel());
    details.classList.add('gliding');
    details.open = open;
    const to = details.getBoundingClientRect().height;
    details.open = true;
    const timing = { duration: ms, easing: GLIDE_EASING };
    for (const child of [...details.children].slice(1)) child.animate({ opacity: open ? [0, 1] : [1, 0] }, timing);
    details.animate({ height: [`${from}px`, `${to}px`] }, timing).onfinish = () => {
      details.classList.remove('gliding');
      details.open = open;
      if (done) done();
    };
  }

  // A question taller than this many lines shows only its first until a click opens it.
  const FOLDED_QUESTION_LINES = 15.5;
  const NEXT_TASK = 'Next task';
  // Below this many characters on so few lines, a question cannot be that tall: it is not measured.
  const SHORT_QUESTION_CHARACTERS = 600;
  const QUESTION_GLIDE_MS = 300;
  // Open and taller than this share of the transcript, the question scrolls inside its bubble.
  const QUESTION_CAP = 0.6;
  // A pinned question slides off the top, or back on, in 0.2 s as the next question comes into view or leaves it.
  const PIN_SLIDE_MS = 200;
  // Swift's thumbnail trims a screenshot's shadow: the picture is cut to its pixels at least this opaque.
  const OPAQUE_ALPHA = 230;
  const THUMBNAIL_PX = 360;
  const HOVER_PREVIEW_GAP_PX = 8;
  const SPARKLE = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2c.6 5.2 4.8 9.4 10 10-5.2.6-9.4 4.8-10 10-.6-5.2-4.8-9.4-10-10 5.2-.6 9.4-4.8 10-10z"/></svg>';
  const PHOTO = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="2.5"/><circle cx="9" cy="10" r="1.8"/><path d="m21 16-5-5-9 9"/></svg>';
  const CLOCK_MS = 1000;
  const SECONDS_PER_MINUTE = 60;
  const data = new Map();
  // The row each node was drawn from: a node is drawn again only when its row changed.
  const drawnFrom = new Map();
  const clocks = new Set();
  const sectionNodes = new Map();
  // The HTML each answer and each of its blocks was drawn from: chart.js may resize an iframe.
  const sources = new WeakMap();
  // What a closed fold shows once opened, built only then: an action's command and output, a work block's rows.
  const bodies = new WeakMap();
  const workRows = new WeakMap();
  // The text find.js searches in an answer not drawn, from its HTML.
  const answerTexts = new WeakMap();
  let drawing = null;
  let ids = [];
  let clockTimer = 0;
  // The sections in reading order, the index of each, and those drawn.
  let sectionList = [];
  const sectionIndex = new Map();
  const turnRows = new Set();
  const live = new Set();
  // Rows drawn while a message is applied fade in; rows drawn again as the reader scrolls back do not.
  let entering = false;
  // While a message is applied with the view held at the end, the window is the transcript's end.
  let pinning = false;

  function needsQuestionMeasurement(text) {
    if (text.length > SHORT_QUESTION_CHARACTERS) return true;
    let newline = -1;
    for (let count = 0; count < Math.floor(FOLDED_QUESTION_LINES); count++) {
      newline = text.indexOf('\n', newline + 1);
      if (newline === -1) return false;
    }
    return true;
  }

  // A patch redraws every row it names: a short question whose text did not change keeps its node as it is.
  function canKeepShortQuestion(node, row) {
    if (row.items.length !== 1) return false;
    const item = row.items[0];
    const parts = item.content;
    if (item.from || item.queued ||
        (parts && (parts.length !== 1 || parts[0].type !== 'text'))) return false;

    const text = parts ? parts[0].text : item.text || '';
    if (typeof text !== 'string' || needsQuestionMeasurement(text)) return false;

    const column = node.firstChild;
    const bubble = column?.firstChild;
    const message = bubble?.firstChild;
    const leaf = message?.firstChild;
    return column?.className === 'question' && column === node.lastChild &&
      bubble?.className === 'bubble' && bubble === column.lastChild &&
      !bubble.hasAttribute('data-measure') &&
      message?.className === 'message' && message.dataset.find === String(item.id) &&
      leaf?.nodeType === Node.TEXT_NODE && leaf === message.lastChild && leaf.data === text;
  }

  function userItem(item) {
    const bubble = make('div', item.from ? 'bubble from-agent' : 'bubble');
    if (item.queued) bubble.classList.add('queued');
    if (item.from) bubble.append(make('span', 'from', `from ${item.from}`));
    const message = make('div', 'message');
    message.dataset.find = item.id;
    const parts = userParts(item);
    for (const part of parts) {
      message.append(typeof part === 'string' ? part : part.type === 'paste' ? pastePill(part) : picturePill(part));
    }
    bubble.append(message);
    if (needsQuestionMeasurement(parts.map(part => typeof part === 'string' ? part : part.title).join(''))) bubble.dataset.measure = 'true';
    const column = make('div', 'question');
    column.append(bubble);
    if (item.queued) column.append(queuedHint());
    return column;
  }

  function queuedHint() {
    const hint = make('p', 'unread', 'Not read yet');
    hint.append(make('kbd', 'apart', '↑'), 'edit', make('kbd', 'apart', '⇧'), make('kbd', '', '↩'), 'send now');
    return hint;
  }

  function userParts(item) {
    const parts = item.content || [{ type: 'text', text: item.text || '' }];
    const named = new Map(parts.flatMap(part => part.pictures || []).map(picture => ['[' + picture.title + ']', picture]));
    const result = parts.flatMap(part => {
      if (part.type !== 'text') return [part];
      if (!named.size) return [part.text];
      let start = 0;
      const inline = [];
      for (const match of part.text.matchAll(/\[Image #\d+\]/g)) {
        const picture = named.get(match[0]);
        if (!picture) continue;
        named.delete(match[0]);
        inline.push(part.text.slice(start, match.index), picture);
        start = match.index + match[0].length;
      }
      return [...inline, part.text.slice(start)];
    });
    return result.flatMap(part => part.type === 'pictures' ? part.pictures.filter(picture => named.has('[' + picture.title + ']')) : [part]);
  }

  function picturePill(picture) {
    const button = make('button', 'picture attachment-pill image-pill');
    button.type = 'button';
    if (picture.src) {
      button.dataset.src = picture.src;
      const image = make('img');
      image.alt = '';
      image.addEventListener('error', () => image.replaceWith(missingPicture()), { once: true });
      image.addEventListener('load', () => trimShadow(image), { once: true });
      image.src = picture.src;
      button.append(image);
    } else {
      button.append(missingPicture());
      button.disabled = true;
    }
    button.append(picture.title);
    return button;
  }

  function pastePill(part) {
    const details = make('details', 'paste-attachment');
    details.open = true;
    details.append(make('summary', 'attachment-pill paste-pill', part.title), make('span', 'paste-text', part.text.replace(/[\r\n]+$/, '')));
    return details;
  }

  function missingPicture() {
    const missing = make('span', 'missing');
    missing.innerHTML = PHOTO;
    return missing;
  }

  // A screenshot's transparent shadow margin is cut away, as Swift's `opaqueCrop`, so the card shows the window itself.
  function trimShadow(image) {
    const scale = Math.min(1, THUMBNAIL_PX / Math.max(image.naturalWidth, image.naturalHeight));
    const width = Math.max(1, Math.round(image.naturalWidth * scale)), height = Math.max(1, Math.round(image.naturalHeight * scale));
    const canvas = document.createElement('canvas');
    canvas.width = width;
    canvas.height = height;
    const context = canvas.getContext('2d', { willReadFrequently: true });
    context.drawImage(image, 0, 0, width, height);
    let pixels;
    try { pixels = context.getImageData(0, 0, width, height).data; } catch { return; }
    let left = width, right = -1, top = height, bottom = -1;
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        if (pixels[(y * width + x) * 4 + 3] < OPAQUE_ALPHA) continue;
        if (x < left) left = x;
        if (x > right) right = x;
        if (y < top) top = y;
        if (y > bottom) bottom = y;
      }
    }
    if (right < 0 || (left === 0 && top === 0 && right === width - 1 && bottom === height - 1)) return;
    const crop = document.createElement('canvas');
    crop.width = right - left + 1;
    crop.height = bottom - top + 1;
    crop.getContext('2d').drawImage(canvas, left, top, crop.width, crop.height, 0, 0, crop.width, crop.height);
    image.src = crop.toDataURL();
  }

  // An answer keeps its own ending; one that asks nothing is followed by its next task's question, marked as the task's.
  function answerHtml(item) {
    const task = item.endedTurn && window.vcxSessionSteps?.task(item.id);
    if (!task || /<p class="answer (next|waiting)">/.test(item.html)) return item.html;
    const band = make('p', 'answer task');
    band.append(make('span', 'task-label', task.question ? `${NEXT_TASK}: ${task.title}` : NEXT_TASK), task.question || task.title);
    return item.html + band.outerHTML;
  }

  // The next task under the last answer, as its band says it: what `/r` quotes above his reply.
  function nextTask() {
    for (let index = ids.length - 1; index >= 0; index--) {
      const row = data.get(ids[index]);
      if (!row || row.kind === 'user') return null;
      if (row.kind !== 'assistant') continue;
      const item = row.items.findLast(item => item.type === 'agentMessage');
      if (!item?.endedTurn) return null;
      const box = document.createElement('template');
      box.innerHTML = answerHtml(item);
      const band = [...box.content.querySelectorAll('p.answer.next, p.answer.task')].pop();
      if (!band) return null;
      const label = band.querySelector('.task-label');
      label?.remove();
      return { label: label?.textContent || NEXT_TASK, text: band.textContent.trim().replace(/\s+/g, ' ') };
    }
    return null;
  }

  const providerName = item => item.provider || meta.providerLabel || 'Assistant';

  function nameLabel(name) {
    const label = make('p', 'label');
    label.innerHTML = SPARKLE;
    label.append(make('span', 'provider', name));
    return label;
  }

  // A streamed answer is redrawn in place: its unchanged blocks stay, so a chart frame in it is not loaded again.
  function answerItem(item) {
    let kept = drawing?.firstElementChild;
    while (kept && !(kept.classList.contains('answer-item') && kept.dataset.item === item.id)) {
      kept = kept.nextElementSibling;
    }
    const block = kept || make('div', 'answer-item');
    const label = providerName(item);
    if (!kept) {
      block.dataset.item = item.id;
      const prose = make('div', 'prose');
      prose.dataset.find = item.id;
      block.append(nameLabel(label), prose);
    } else if (block.firstChild.lastChild.textContent !== label) {
      block.firstChild.lastChild.textContent = label;
    }
    morph(block.lastChild, answerHtml(item));
    return block;
  }

  function linkSessions(prose) {
    if (!sessionIds.size) return;
    const walker = document.createTreeWalker(prose, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node;) {
      const next = walker.nextNode();
      if (!node.parentElement?.closest('a, pre')) {
        const parts = [];
        let end = 0;
        for (const match of node.data.matchAll(SESSION_ID)) {
          const id = sessionIds.get(match[0].toUpperCase());
          if (!id) continue;
          const link = make('a', '', match[0]);
          link.href = `#session-${id}`;
          link.dataset.sessionId = id;
          parts.push(node.data.slice(end, match.index), link);
          end = match.index + match[0].length;
        }
        if (parts.length) node.replaceWith(...parts, node.data.slice(end));
      }
      node = next;
    }
  }

  function showSessionLinks(entries) {
    const ids = new Map();
    for (const { id } of entries) {
      const full = id.toUpperCase();
      const short = full.split('-')[0];
      ids.set(full, id);
      if (short !== full) ids.set(short, ids.has(short) ? null : id);
    }
    if (ids.size === sessionIds.size && [...ids].every(([key, id]) => sessionIds.get(key) === id)) return;
    sessionIds = ids;
    for (const link of list.querySelectorAll('a[data-session-id]')) {
      if (ids.get(link.textContent.toUpperCase()) !== link.dataset.sessionId) link.replaceWith(link.textContent);
    }
    for (const prose of list.querySelectorAll('.prose')) linkSessions(prose);
  }

  // Moving a frame reloads it: the blocks that did not change are left where they are, the others come and go around them.
  function morph(prose, html) {
    if (sources.get(prose) === html) return;
    sources.set(prose, html);
    const fresh = document.createElement('template');
    fresh.innerHTML = html;
    if (!prose.firstChild) {
      for (const node of fresh.content.children) sources.set(node, node.outerHTML);
      linkSessions(fresh.content);
      prose.append(fresh.content);
      return;
    }
    const old = [...prose.childNodes];
    const next = Array.from(fresh.content.childNodes, (node, index) => {
      const was = old[index];
      if (node.nodeType === Node.ELEMENT_NODE) {
        const source = node.outerHTML;
        if (was && was.nodeType === node.nodeType && sources.get(was) === source) return was;
        sources.set(node, source);
        linkSessions(node);
        return node;
      }
      return was && was.nodeType === node.nodeType && was.data === node.data ? was : node;
    });
    for (let index = 0; index < old.length; index++) {
      if (old[index] !== next[index]) old[index].remove();
    }
    let cursor = prose.firstChild;
    for (const node of next) {
      if (node === cursor) cursor = cursor.nextSibling;
      else prose.insertBefore(node, cursor);
    }
  }

  function minutes(seconds) {
    const whole = Math.max(0, Math.floor(seconds));
    return `${Math.floor(whole / SECONDS_PER_MINUTE)}:${String(whole % SECONDS_PER_MINUTE).padStart(2, '0')}`;
  }

  function tick() {
    const now = Date.now() / CLOCK_MS;
    for (const clock of clocks) {
      if (clock.isConnected) clock.textContent = minutes(now - Number(clock.dataset.since));
      else clocks.delete(clock);
    }
    if (!clocks.size) {
      clearInterval(clockTimer);
      clockTimer = 0;
    }
  }

  const actionTemplate = make('details', 'action');
  const actionSummary = make('summary');
  actionSummary.append(make('span', 'icon'), make('span', 'title'));
  actionTemplate.append(actionSummary);

  function actionItem(item) {
    const action = actionTemplate.cloneNode(true);
    if (item.failed) action.className = 'action failed';
    action.firstElementChild.lastElementChild.textContent = item.title || item.type;
    bindFold(action, item.id, action.className);
    if (item.startedAt) {
      const clock = make('span', 'clock', minutes(Date.now() / CLOCK_MS - item.startedAt));
      clock.dataset.since = item.startedAt;
      clocks.add(clock);
      action.firstChild.append(clock);
      if (!clockTimer) clockTimer = setInterval(tick, CLOCK_MS);
    } else if (typeof item.seconds === 'number') {
      action.firstChild.append(make('span', 'clock', minutes(item.seconds)));
    }
    if (action.open) actionBody(action, item);
    else bodies.set(action, item);
    return action;
  }

  function actionBody(action, item) {
    if (item.command) action.append(make('pre', 'command', item.command));
    if (item.output) action.append(make('pre', 'output', item.output));
  }

  // Builds what a fold shows open, the first time it opens.
  function openBody(details) {
    const item = bodies.get(details);
    if (item) {
      bodies.delete(details);
      actionBody(details, item);
    }
    const blockRows = workRows.get(details);
    if (blockRows) place(details, [details.firstElementChild, ...blockRows.map(nodeOf)]);
  }

  function turnBubble(turn, body) {
    const bubble = make('div', 'turn-bubble');
    const color = window.vcxModels.COLORS[turn.speaker];
    bubble.dataset.speaker = turn.speaker;
    if (color) bubble.style.setProperty('--speaker', color);
    bubble.append(make('span', 'speaker', window.vcxModels.speaker(turn, meta)), body);
    return bubble;
  }

  function debateItem(item) {
    const debate = make('div', 'debate');
    const turns = item.turns || [];
    for (const turn of turns) {
      const prose = make('div', 'prose');
      prose.innerHTML = turn.html;
      linkSessions(prose);
      debate.append(turnBubble(turn, prose));
    }
    if (!turns.length) {
      const asked = window.vcxModels.asked(item.command || item.title || '');
      const text = item.status === 'inProgress' ? `Asking ${asked}…` : item.failed ? `The round failed: ${item.title}` : item.title;
      const waiting = make('p', 'waiting');
      if (item.status === 'inProgress') waiting.append(make('span', 'spinner'));
      waiting.append(text);
      debate.append(turnBubble({ speaker: window.vcxProviders.host().name }, waiting));
    }
    return debate;
  }

  function noticeItem(item) {
    const notice = make('div', 'notice-line');
    notice.append(make('p', 'notice-text', item.text));
    if (item.link) {
      const link = make('a', 'notice-link', item.link.label);
      link.href = item.link.path;
      notice.append(link);
    }
    return notice;
  }

  // A question he answered in the question panel, kept in the chat: what was asked, then what he chose.
  function answeredItem(item) {
    const card = make('div', item.dismissed ? 'asked dismissed' : 'asked');
    const head = make('p', 'question-head');
    const title = item.dismissed ? 'Question dismissed' : item.questions.length > 1 ? 'Your answers' : 'Your answer';
    const header = item.questions.length === 1 && item.questions[0].header;
    head.append(make('span', 'question-icon'), make('span', 'question-title', [title, header].filter(Boolean).join(' · ')));
    card.append(head);
    for (const asked of item.questions) {
      const entry = make('div', 'asked-question');
      entry.append(make('p', 'question-text', asked.question));
      if (asked.answers.length) entry.append(...asked.answers.map(answer => make('p', 'asked-answer', answer)));
      else if (!item.dismissed) entry.append(make('p', 'asked-none', 'No answer'));
      card.append(entry);
    }
    return card;
  }

  function peerItem(item) {
    const first = (item.text || '').split('\n')[0];
    const peer = make('p', item.failed ? 'peer-line failed' : 'peer-line', item.title + (first ? ` · ${first}` : ''));
    peer.dataset.direction = item.direction || 'received';
    // Swift `PeerLine`: a click asks Fleet to bring up the window or tab of the session on the other end.
    peer.role = 'button';
    peer.classList.add('react');
    peer.addEventListener('click', () => item.peer && post({ type: 'focusPeer', pid: item.peer.pid, startedAt: item.peer.startedAt }));
    return peer;
  }

  // A closed action whose item did not change keeps its node: a streamed update redraws its whole row.
  function canKeepAction(action, old, item) {
    return action && old && item.type !== 'agentMessage' &&
      item.type === old.type && item.id === old.id &&
      !item.startedAt && !old.startedAt && !unfolded.has(item.id) &&
      item.failed === old.failed && item.title === old.title &&
      item.seconds === old.seconds && item.command === old.command &&
      item.output === old.output &&
      !action.open && !action.classList.contains('gliding') &&
      !action.classList.contains('opened');
  }

  function actionContent(items, oldItems) {
    if (!oldItems) {
      return items.map(item => item.type === 'agentMessage' ? answerItem(item) : actionItem(item));
    }

    let cursor = drawing.firstElementChild;
    let children;
    for (let index = 0; index < items.length; index++) {
      const item = items[index];
      const next = cursor?.nextElementSibling ?? null;
      const child = item.type === 'agentMessage' ? answerItem(item) :
        canKeepAction(cursor, oldItems[index], item) ? cursor : actionItem(item);

      if (!children && child !== cursor) {
        children = [];
        for (let kept = drawing.firstElementChild; kept !== cursor; kept = kept.nextElementSibling) {
          children.push(kept);
        }
      }
      if (children) children.push(child);
      cursor = next;
    }

    if (children) return children;
    while (cursor) {
      const next = cursor.nextElementSibling;
      cursor.remove();
      cursor = next;
    }
    return null;
  }

  function content(row, previous) {
    const items = row.items;
    switch (row.kind) {
      case 'user': return items.map(userItem);
      case 'assistant':
      case 'linked': return items.filter(item => item.type === 'agentMessage').map(answerItem);
      case 'debate': return items.slice(0, 1).map(debateItem);
      case 'notice': return items.map(noticeItem);
      case 'answered': return items.map(answeredItem);
      case 'peer': return items.map(peerItem);
      default: return actionContent(items, detailsOn ? undefined : previous?.items);
    }
  }

  function nodeOf(row) {
    const node = rows.get(row.id);
    return node && drawnFrom.get(row.id) === row ? node : draw(row);
  }

  function draw(row) {
    let node = rows.get(row.id);
    const previous = node ? drawnFrom.get(row.id) : undefined;
    drawnFrom.set(row.id, row);
    if (!node) {
      node = make('div', entering ? 'row enter' : 'row');
      node.dataset.row = row.id;
      rows.set(row.id, node);
    }
    const sameKind = previous?.kind === row.kind;
    if (sameKind && row.kind === 'user' && canKeepShortQuestion(node, row)) return node;
    if (!sameKind) node.dataset.kind = row.kind;
    drawing = node;
    const children = content(row, sameKind ? previous : undefined);
    if (children !== null) place(node, children);
    drawing = null;
    return node;
  }

  function heads(row) {
    return row.kind === 'user' || (row.kind === 'peer' && row.items[0] && row.items[0].direction === 'received');
  }

  // The Swift `conversationSections`: a question, or a message from another session, opens a section.
  function sections() {
    const found = [];
    let current = null;
    for (const id of ids) {
      const row = data.get(id);
      if (!row) continue;
      if (!current || heads(row)) {
        current = { id, question: heads(row) ? row : null, rows: [] };
        found.push(current);
        if (current.question) continue;
      }
      current.rows.push(row);
    }
    return found;
  }

  // The Swift `sectionParts`: the last assistant message answers, earlier ones are notes, tool activity folds into one block.
  function parts(sectionRows) {
    const part = {
      trail: [], debates: [], notes: [], last: null, sent: [], notices: [], answered: [], replied: new Set()
    };
    for (const row of sectionRows) {
      switch (row.kind) {
        case 'assistant':
          if (row.items.length && row.items.every(item => item.sessionTasks && !item.html)) continue;
          if (part.last) part.notes.push(part.last);
          part.last = row;
          continue;
        case 'linked': continue;
        case 'peer': part.sent.push(row); continue;
        case 'notice': part.notices.push(row); continue;
        case 'answered':
          part.answered.push(row);
          if (part.last) part.replied.add(part.last);
          continue;
        case 'debate': part.debates.push(row); break;
        default: part.trail.push(row);
      }
    }
    return part;
  }

  function ended(row) {
    return row.items.some(item => item.endedTurn);
  }

  function sectionNode(id) {
    let node = sectionNodes.get(id);
    if (!node) {
      node = make('section', 'turn');
      node.dataset.section = id;
      sectionNodes.set(id, node);
    }
    return node;
  }

  function counted(count, one, many) {
    return count ? `${count} ${count === 1 ? one : many}` : '';
  }

  function spokenSeconds(seconds) {
    const whole = Math.round(seconds);
    if (whole < SECONDS_PER_MINUTE) return `${whole}s`;
    return `${Math.floor(whole / SECONDS_PER_MINUTE)}m ${String(whole % SECONDS_PER_MINUTE).padStart(2, '0')}s`;
  }

  // How long the section's prompt took to answer, stamped by the worker on the answer that ended the turn.
  function turnSeconds(sectionRows) {
    let found;
    for (const row of sectionRows) for (const item of row.items) if (typeof item.turnSeconds === 'number') found = item.turnSeconds;
    return found;
  }

  // One fold for a section's actions or sent messages.
  function workBlock(key, blockRows, className, seconds) {
    const actions = blockRows.filter(row => row.kind !== 'peer').reduce((sum, row) => sum + row.items.length, 0);
    const sent = blockRows.filter(row => row.kind === 'peer').length;
    let block = sectionNodes.get(key);
    if (!block) {
      const arrow = className === 'sent' ? [make('span', 'chevron')] : [];
      block = fold(key, `work ${className}`, ...arrow, make('span', entering ? 'count enter' : 'count'));
      block.dataset.work = key;
      block.addEventListener('pointerenter', () => { pointedWork = block; });
      block.addEventListener('pointerleave', () => { if (pointedWork === block) pointedWork = null; });
      hoverOpens(block);
      sectionNodes.set(key, block);
    }
    const count = block.querySelector('.count');
    const took = seconds === undefined || !actions ? '' : ` in ${spokenSeconds(seconds)}`;
    const words = [counted(actions, 'action', 'actions') + took, counted(sent, 'message sent', 'messages sent')].filter(Boolean).join(' · ');
    // Rewriting an unchanged count would lay out every section again on each streamed patch.
    if (count.textContent !== words) count.textContent = words;
    workRows.set(block, blockRows);
    // Shut, its actions are not drawn (a gliding block is still open until its glide ends); its sent messages, one
    // short line each, always are.
    if (className === 'sent' || block.open || block.classList.contains('opened') || block.classList.contains('gliding')) openBody(block);
    else place(block, [block.firstElementChild]);
    return block;
  }

  const HOOK_MOMENTS = {
    SessionStart: 'Session start', UserPromptSubmit: 'With your message', PreToolUse: 'Before', PostToolUse: 'After', Stop: 'End of turn'
  };
  // The fold's rows, made once per version of the question: the same object again leaves what is open in it alone.
  const hookRows = new WeakMap();

  function hookRow(section, hooks) {
    let row = hookRows.get(section.question);
    if (!row) {
      const items = hooks.map((hook, at) => {
        const moment = HOOK_MOMENTS[hook.event] || hook.event;
        const when = hook.event.endsWith('ToolUse') ? `${moment} ${hook.tool || 'a tool'}` : moment;
        return { id: `hook:${section.id}:${at}`, type: 'hook', title: `${when} · ${hook.text.split('\n', 1)[0]}`, output: hook.text };
      });
      row = { id: `hooks:${section.id}`, kind: 'activity', items };
      hookRows.set(section.question, row);
    }
    return row;
  }

  // The hooks that gave the agent some text for this question: a small count under it, what each one said once opened.
  function hooksBlock(section) {
    const hooks = section.question ? section.question.items.flatMap(item => item.hooks || []) : [];
    if (!hooks.length) return null;
    const key = `hooks:${section.id}`;
    let block = sectionNodes.get(key);
    if (!block) {
      block = fold(key, 'hooks', make('span', 'count'));
      sectionNodes.set(key, block);
    }
    const count = block.querySelector('.count');
    const words = counted(hooks.length, 'hook', 'hooks');
    if (count.textContent !== words) count.textContent = words;
    workRows.set(block, [hookRow(section, hooks)]);
    if (block.open) openBody(block);
    return block;
  }

  // The line between a question and its answer: who answers (`named`, the answer right under it), then its actions, and
  // the hooks on the right. While the turn runs, the status line holds its thought and count: the actions come once it
  // ends, beside the name.
  function countsLine(section, part, working, kept, named) {
    const keep = (key, create) => {
      kept.add(key);
      if (!sectionNodes.has(key)) sectionNodes.set(key, create());
      return sectionNodes.get(key);
    };
    const actions = part.trail.length && !working ? workBlock(`work:${section.id}`, part.trail, 'trail', turnSeconds(section.rows)) : null;
    const hooks = hooksBlock(section);
    if (actions) kept.add(`work:${section.id}`);
    if (hooks) kept.add(`hooks:${section.id}`);
    let name = null;
    if (named) {
      const provider = providerName(named.items[0]);
      name = keep(`name:${section.id}`, () => nameLabel(provider));
      if (name.lastChild.textContent !== provider) name.lastChild.textContent = provider;
    }
    if (actions) place(actions.firstElementChild, [name, actions.querySelector('.count')].filter(Boolean));
    const blocks = [actions || name, hooks].filter(Boolean);
    if (!blocks.length) return null;
    const line = keep(`counts:${section.id}`, () => make('div', 'counts'));
    place(line, blocks);
    return line;
  }

  // WebKit replays the pointer's last move after every scroll: a hover that comes with no move of its own is the
  // transcript sliding under a pointer at rest, as when it follows a streaming answer, not the reader pointing.
  let pointer = null;
  document.addEventListener('pointermove', event => { pointer = [event.clientX, event.clientY]; }, true);
  const resting = event => pointer !== null && pointer[0] === event.clientX && pointer[1] === event.clientY;

  let hoveredWork = null;
  // The work block under the pointer, which Escape shuts.
  let pointedWork = null;
  function previewWork(block) {
    if (block.classList.contains('opened')) return;
    block.dataset.hovered = 'true';
    growDown();
    glide(block, true);
  }

  document.addEventListener('keydown', event => {
    if (event.key === 'Meta' && !event.repeat && hoveredWork?.isConnected) previewWork(hoveredWork);
  }, true);

  function hoverOpens(block) {
    const commandHover = block.classList.contains('trail');
    const trigger = block.firstElementChild.firstElementChild;
    trigger.addEventListener('pointerenter', event => {
      if (commandHover) {
        hoveredWork = block;
        if (!event.metaKey) return;
      }
      if (!(atEnd && resting(event))) previewWork(block);
    });
    trigger.addEventListener('pointerleave', () => {
      if (hoveredWork === block) hoveredWork = null;
    });
    block.addEventListener('pointerleave', event => {
      if (block.dataset.hovered !== 'true') return;
      delete block.dataset.hovered;
      // Left by the answer streaming past the pointer: rising to its section would drop the end being followed.
      if (atEnd && resting(event)) return glide(block, false);
      // Scrolled inside it, the transcript rises to its section's top first, then it shuts: shut at once, the view
      // went blank under that offset until the scroll caught up.
      const section = block.closest('.turn') || block;
      const above = section.getBoundingClientRect().top - transcript.getBoundingClientRect().top - parseFloat(getComputedStyle(transcript).paddingTop);
      if (block.getBoundingClientRect().top >= transcript.getBoundingClientRect().top) return glide(block, false);
      readerAt = performance.now();
      if (reducedMotion.matches) {
        transcript.scrollTop += above;
        return glide(block, false);
      }
      transcript.scrollTo({ top: transcript.scrollTop + above, behavior: 'smooth' });
      setTimeout(() => { if (block.dataset.hovered !== 'true') glide(block, false); }, REVEAL_MS);
    });
  }

  // Moves only the nodes out of place: a patch that adds one row moves one node, not the thread.
  function place(parent, children) {
    let cursor = parent.firstElementChild;
    let wanted;
    for (const child of children) {
      if (cursor && child !== cursor) {
        wanted ??= new Set(children);
        while (cursor && !wanted.has(cursor)) {
          const obsolete = cursor;
          cursor = cursor.nextElementSibling;
          obsolete.remove();
        }
      }
      if (child === cursor) cursor = cursor.nextElementSibling;
      else parent.insertBefore(child, cursor);
    }
    while (cursor) {
      const next = cursor.nextElementSibling;
      cursor.remove();
      cursor = next;
    }
  }

  // A message can become a thought when the next tool starts. Only a confirmed answer can stream in the chat.
  // Of the answers to one question, only the newest is shown, with those he replied to through a question card
  // (03/12: "I must no longer see the old answers between my last question and the current result").
  function spokenRows(part) {
    const said = (part.last ? [...part.notes, part.last] : part.notes)
      .filter(row => ended(row) || (row === part.last && !row.items.some(item => item.thought) &&
        (!turnRows.has(row) || row.items.some(item => item.finalAnswer))));
    return said.filter((row, at) => at === said.length - 1 || part.replied.has(row));
  }

  // An answer on the page that a newer one replaces shrinks away instead of vanishing. A hidden window draws no
  // frames and would never end the motion, so there it goes at once.
  const leaving = new WeakSet();
  function leavingNode(row) {
    const node = rows.get(row.id);
    if (!node?.isConnected || document.hidden) return null;
    if (!leaving.has(node)) {
      leaving.add(node);
      const from = { height: `${node.offsetHeight}px`, opacity: 1 };
      const to = reducedMotion.matches ? { ...from, opacity: 0 } : { height: '0px', marginTop: '0px', marginBottom: '0px', paddingTop: '0px', paddingBottom: '0px', opacity: 0 };
      node.style.overflow = 'hidden';
      node.animate([from, to], { duration: WORK_GLIDE_MS, easing: 'ease-out', fill: 'forwards' }).finished.then(() => node.remove(), () => node.remove());
    }
    return node;
  }

  const busyAt = at => Boolean(meta.busy) && at === sectionList.length - 1;

  function sectionChildren(section, working, kept) {
    const part = parts(section.rows);
    const children = [];
    if (section.question) {
      const question = nodeOf(section.question);
      question.classList.toggle('heading', true);
      children.push(question);
    }
    const answers = part.debates.map(nodeOf);
    const spoken = spokenRows(part);
    const spokenNodes = spoken.map(nodeOf);
    spoken.forEach((row, at) => {
      const node = spokenNodes[at];
      const final = row === part.last;
      node.classList.toggle('lead', at === 0);
      node.classList.toggle('final', final);
      node.classList.toggle('settled', final && !working);
    });
    // His answers to the agent's questions stand between the answers, where he gave them.
    for (const row of section.rows) {
      if (row.kind === 'answered') answers.push(nodeOf(row));
      else if (row.kind === 'linked' && row.items.some(item => item.html)) answers.push(nodeOf(row));
      else if (spoken.includes(row)) answers.push(spokenNodes[spoken.indexOf(row)]);
      else if (row.kind === 'assistant' && ended(row) && spoken.length) {
        const node = leavingNode(row);
        if (node) answers.push(node);
      }
    }
    // An older answer still shrinking away does not part the name from the answer that replaces it.
    const named = spoken.length > 0 && answers.find(node => !leaving.has(node)) === spokenNodes[0];
    if (spoken.length) spokenNodes[0].classList.toggle('named', named);
    const counts = countsLine(section, part, working, kept, named ? spoken[0] : null);
    if (counts) children.push(counts);
    children.push(...answers);
    if (part.sent.length) {
      kept.add(`sent:${section.id}`);
      children.push(workBlock(`sent:${section.id}`, part.sent, 'sent'));
    }
    children.push(...part.notices.map(nodeOf));
    return children;
  }

  function questionText(item) {
    return userParts(item).map(part => typeof part === 'string' ? part : part.title + (part.text || '')).join('');
  }

  function answerText(item) {
    const html = answerHtml(item);
    const cached = answerTexts.get(item);
    if (cached?.html === html) return cached.text;
    const fresh = document.createElement('template');
    fresh.innerHTML = html;
    const text = fresh.content.textContent;
    answerTexts.set(item, { html, text });
    return text;
  }

  function guess(section) {
    const part = parts(section.rows);
    const shown = [...part.debates, ...part.notices, ...part.answered, ...spokenRows(part)];
    let lines = 0;
    if (section.question) {
      const text = section.question.items.map(item => item.content ? questionText(item) : item.text || '').join('');
      lines += Math.min(FOLDED_QUESTION_LINES, Math.ceil(text.length / GUESS_LINE_CHARACTERS));
    }
    for (const row of shown) {
      const characters = row.items.reduce((sum, item) => sum + (item.html || item.text || '').length, 0);
      lines += Math.ceil(characters * GUESS_HTML_TEXT_SHARE / GUESS_LINE_CHARACTERS);
    }
    const blocks = (section.question ? 1 : 0) + shown.length + (part.trail.length ? 1 : 0) + (part.sent.length ? 1 : 0);
    return blocks * GUESS_ROW_PX + lines * GUESS_LINE_PX;
  }

  // A section not drawn is an empty box of its last drawn height, or of a guess when it was never drawn.
  function hold(node, px) {
    const height = `${px}px`;
    if (node.held === height) return;
    node.held = height;
    node.style.height = height;
  }

  function fill(at, kept = new Set()) {
    const section = sectionList[at];
    const node = sectionNode(section.id);
    if (node.held) {
      node.held = '';
      node.style.removeProperty('height');
    }
    place(node, sectionChildren(section, busyAt(at), kept));
  }

  function release(id, height) {
    const node = sectionNodes.get(id);
    node.measured = height;
    node.replaceChildren();
    hold(node, height);
    sectionNodes.delete(`counts:${id}`);
    sectionNodes.delete(`name:${id}`);
    sectionNodes.delete(`hooks:${id}`);
    sectionNodes.delete(`work:${id}`);
    sectionNodes.delete(`sent:${id}`);
    live.delete(id);
  }

  // The first and last index of the sections whose box meets [from, to] in the viewport: they stand in reading
  // order, so each end is found by halving.
  function meeting(from, to) {
    const box = at => sectionNodes.get(sectionList[at].id).getBoundingClientRect();
    let low = 0, high = sectionList.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (box(middle).bottom < from) low = middle + 1;
      else high = middle;
    }
    const first = low;
    high = sectionList.length;
    while (low < high) {
      const middle = (low + high) >> 1;
      if (box(middle).top <= to) low = middle + 1;
      else high = middle;
    }
    return [first, low - 1];
  }

  // Draws the sections near the view and empties those far from it. Held at the end, the window is the end;
  // otherwise the first section in view keeps its place on screen as the ones above it change height.
  function slide(pinned) {
    let changed = false;
    for (let pass = 0; pass < SLIDE_PASSES && sectionList.length; pass++) {
      const screen = Math.max(transcript.clientHeight, MIN_SCREEN_PX);
      const view = transcript.getBoundingClientRect();
      const bottom = pinned ? list.getBoundingClientRect().bottom : view.bottom;
      const top = pinned ? bottom - screen : view.top;
      const [first, last] = meeting(top - screen * DRAW_SCREENS, bottom + screen * DRAW_SCREENS);
      const [keepFirst, keepLast] = meeting(top - screen * KEEP_SCREENS, bottom + screen * KEEP_SCREENS);
      const drops = [...live].filter(id => sectionIndex.get(id) < keepFirst || sectionIndex.get(id) > keepLast);
      const adds = [];
      for (let at = first; at <= last; at++) if (!live.has(sectionList[at].id)) adds.push(at);
      if (!adds.length && !drops.length) break;
      changed = true;
      // A section still held at a guessed height grows or shrinks once drawn, moving what is read under it: the
      // anchor is the first section in view that is already drawn, else the top one.
      const [seenFirst, seenLast] = meeting(top, bottom);
      let anchorAt = pinned ? -1 : seenFirst;
      for (let at = seenFirst; !pinned && at <= seenLast; at++) if (live.has(sectionList[at].id)) { anchorAt = at; break; }
      const anchor = anchorAt >= 0 && anchorAt < sectionList.length ? sectionNodes.get(sectionList[anchorAt].id) : null;
      const anchorTop = anchor ? anchor.getBoundingClientRect().top : 0;
      const heights = drops.map(id => sectionNodes.get(id).getBoundingClientRect().height);
      drops.forEach((id, index) => release(id, heights[index]));
      for (const at of adds) {
        live.add(sectionList[at].id);
        fill(at);
      }
      settle();
      if (anchor) transcript.scrollTop += anchor.getBoundingClientRect().top - anchorTop;
    }
    return changed;
  }

  // Nodes no longer on the page are let go: a section emptied, a work block shut.
  function collect() {
    for (const [id, node] of rows) {
      if (node.isConnected) continue;
      rows.delete(id);
      drawnFrom.delete(id);
    }
  }

  // The window follows the reader's scroll: find.js searches again what came into view.
  function slideNow(pinned = false) {
    if (!slide(pinned)) return;
    collect();
    if (window.vcxFind) vcxFind.refresh();
  }

  function arrange() {
    // Newest first for the status line. A message sent mid-turn opens a section but keeps the same turn.
    turnRows.clear();
    if (meta.busy) {
      for (let at = ids.length - 1; at >= 0; at--) {
        const row = data.get(ids[at]);
        if (!row || ended(row)) break;
        turnRows.add(row);
      }
    }
    sectionList = sections();
    sectionIndex.clear();
    const kept = new Set();
    const nodes = sectionList.map((section, index) => {
      const node = sectionNode(section.id);
      sectionIndex.set(section.id, index);
      kept.add(section.id);
      // A question with no answer yet sits close above the next one, as Swift's.
      node.classList.toggle('unanswered', section.rows.length === 0 && index !== sectionList.length - 1);
      if (live.has(section.id)) fill(index, kept);
      else hold(node, node.measured ?? guess(section));
      return node;
    });
    for (const id of [...live]) if (!sectionIndex.has(id)) live.delete(id);
    for (const key of [...sectionNodes.keys()]) if (!kept.has(key)) sectionNodes.delete(key);
    place(list, nodes);
    slide(pinning);
    collect();
  }

  function order(next) {
    ids = next;
    const known = new Set(next);
    for (const id of data.keys()) {
      if (known.has(id)) continue;
      rows.delete(id);
      data.delete(id);
      drawnFrom.delete(id);
    }
  }

  // The status line, the title, the chips and the notice are chrome.js's: the rows only need the metadata.
  function describe(next) {
    meta = next;
  }

  function updateSessionSteps() {
    for (const id of window.vcxSessionSteps?.update(ids, data, meta.recordID || meta.threadID) || []) drawnFrom.delete(id);
  }

  document.addEventListener('vcx:task-deleted', () => {
    updateSessionSteps();
    arrange();
  });

  function apply(message) {
    if (window.composer) composer.receive(message);
    if (message.type === 'full') {
      // Rows already drawn keep their nodes, so a worker's swap or reconnect does not fade the transcript in again;
      // order() and arrange() drop the ones the new state no longer holds.
      describe(message.meta);
      for (const row of message.rows) data.set(row.id, row);
      order(message.rows.map(row => row.id));
      updateSessionSteps();
      arrange();
    } else if (message.type === 'patch') {
      const changed = message.rows || [];
      let next = message.order;
      if (!next) {
        const fresh = [];
        for (const row of changed) {
          if (!data.has(row.id)) fresh.push(row.id);
        }
        if (fresh.length) next = ids.concat(fresh);
      }
      const label = meta.modelLabel;
      const record = meta.recordID || meta.threadID;
      const stepsChanged = next || changed.some(row => {
        const previous = data.get(row.id);
        return previous?.items.some(item => item.sessionTasks) || row.items.some((item, index) =>
          item.sessionTasks || (item.type === 'agentMessage' && item.id !== previous?.items[index]?.id));
      });
      for (const row of changed) data.set(row.id, row);
      if (next) order(next);
      if (message.meta) describe(message.meta);
      if (stepsChanged || (message.meta && record !== (meta.recordID || meta.threadID))) updateSessionSteps();
      // A debate names this session's own turns after its model.
      if (meta.modelLabel !== label) for (const [id, row] of data) if (row.kind === 'debate') drawnFrom.delete(id);
      arrange();
    }
  }

  // What find.js searches, in reading order: a drawn section's own nodes, else the text of its question and of its
  // answer as they would be drawn.
  function findable() {
    return sectionList.flatMap(section => {
      if (live.has(section.id)) return [{ element: sectionNodes.get(section.id) }];
      const found = [];
      const question = section.question;
      if (question && question.kind === 'user') for (const item of question.items) found.push({ row: question.id, text: questionText(item) });
      const part = parts(section.rows);
      if (part.last && spokenRows(part).includes(part.last)) {
        for (const item of part.last.items) if (item.type === 'agentMessage') found.push({ row: part.last.id, text: answerText(item) });
      }
      return found;
    });
  }

  // Brings the section holding a row into view and draws it, for find.js to land on a match there.
  function reveal(id) {
    const at = sectionList.findIndex(section => section.question?.id === id || section.rows.some(row => row.id === id));
    if (at < 0) return;
    atEnd = false;
    readerAt = performance.now();
    const node = sectionNodes.get(sectionList[at].id);
    transcript.scrollTop += node.getBoundingClientRect().top - transcript.getBoundingClientRect().top;
    slideNow();
    $('latest').hidden = atEnd;
  }

  function settle() {
    for (const card of list.querySelectorAll('.prose .table:not([data-fitted])')) fitTable(card);
    measureQuestions();
  }

  // Applied at once, with no requestAnimationFrame: a window that is hidden or covered gets no frames.
  function receive(message) {
    if (message.type === 'tasks') showSessionLinks(message.entries || []);
    // A draft saved as he types comes back as a patch with no rows: it must not pull a reader near the end down to it.
    const redraws = message.type === 'full' || Boolean(message.rows || message.order);
    const pinned = sent || (redraws && atEnd);
    const before = data.size;
    entering = true;
    pinning = pinned;
    apply(message);
    if (hoveredImage && !hoveredImage.isConnected) hideImageHover();
    entering = false;
    pinning = false;
    if (data.size > before) sent = false;
    const empty = $('empty');
    const hasRows = data.size > 0;
    if (empty.hidden !== hasRows) empty.hidden = hasRows;
    if (window.vcxFind) vcxFind.refresh();
    if (window.vcxQuestions) vcxQuestions.receive(message, meta);
    settle();
    if (pinned) {
      if (drift && data.size > before) glideToEnd();
      toEnd();
    }
    if (!atEnd) reachedEnd();
    const latest = $('latest');
    if (latest.hidden !== atEnd) latest.hidden = atEnd;
    liftPinned();
    post({ type: 'rendered', serial: message.serial });
  }

  // One edit, one `restyled`: the core counts edits, so the page answers once every sheet has loaded again.
  function restyle(version) {
    const loads = [...document.querySelectorAll('link[rel="stylesheet"]')].map(link => new Promise(done => {
      link.addEventListener('load', done, { once: true });
      link.addEventListener('error', done, { once: true });
      link.href = `${link.href.split('?')[0]}?v=${version}`;
    }));
    Promise.all(loads).then(() => post({ type: 'restyled', version }));
  }

  // Laid out at its natural width first: when that is wider than the room, its long columns keep at least the floor,
  // its short ones their whole width (else "Severity" wraps a letter a line), and the card scrolls sideways, as
  // Swift's `tableColumnWidths`.
  function fitTable(card) {
    card.dataset.fitted = 'true';
    const table = card.querySelector('table');
    const head = table && table.rows[0];
    if (!head) return;
    table.classList.add('measuring');
    const natural = [...head.cells].map(cell => cell.getBoundingClientRect().width);
    table.classList.remove('measuring');
    if (natural.reduce((sum, width) => sum + width, 0) <= card.clientWidth) return;
    [...head.cells].forEach((cell, index) => {
      cell.style.minWidth = `${Math.min(natural[index], TABLE_COLUMN_FLOOR_PX)}px`;
    });
  }

  // Read every height first, then fold: one layout for a whole thread, none when no question waits.
  function measureQuestions() {
    const waiting = list.querySelectorAll('.bubble[data-measure]');
    if (!waiting.length) return;

    // Clear bookkeeping attributes before the first layout read.
    for (const bubble of waiting) delete bubble.dataset.measure;

    const limit = FOLDED_QUESTION_LINES * parseFloat(getComputedStyle(transcript).lineHeight);
    const tall = Array.from(waiting, bubble => bubble.querySelector('.message').scrollHeight > limit);
    waiting.forEach((bubble, index) => {
      if (bubble.classList.contains('long') !== tall[index]) {
        bubble.classList.toggle('long', tall[index]);
      }
    });
  }

  // Changes the question's height on one clock with its text, as Swift's `.smooth(duration: 0.3)`.
  function openQuestion(bubble, open) {
    if (bubble.classList.contains('open') === open) return;
    const message = bubble.querySelector('.message');
    const from = message.getBoundingClientRect().height;
    message.style.maxHeight = `${transcript.clientHeight * QUESTION_CAP}px`;
    const row = bubble.closest('.row.heading.stuck');
    if (open && !row) growDown();
    bubble.classList.toggle('open', open);
    if (!open && row && bubble.classList.contains('long')) shrinkPinnedRow(row);
    if (reducedMotion.matches) return;
    const to = message.getBoundingClientRect().height;
    message.animate({ height: [`${from}px`, `${to}px`] }, { duration: QUESTION_GLIDE_MS, easing: GLIDE_EASING });
  }

  // A long question opened in its place, then pinned, still holds its open height: shut, it would leave a hole that
  // tall under its first line. Its row shrinks with it, and what follows comes up to it without sliding beneath it.
  function shrinkPinnedRow(row) {
    const section = row.parentElement;
    const from = row.offsetHeight;
    row.style.removeProperty('height');
    const to = row.offsetHeight;
    row.style.height = `${Math.min(from, to)}px`;
    if (to >= from) return;

    const above = () => transcript.getBoundingClientRect().top - section.getBoundingClientRect().top;
    const start = above();
    const end = Math.max(0, start - (from - to));
    const clicked = readerAt;
    const follow = () => {
      if (!row.isConnected || readerAt !== clicked) return;
      const share = (from - row.getBoundingClientRect().height) / (from - to);
      transcript.scrollTop += start + (end - start) * share - above();
    };
    if (reducedMotion.matches) return follow();
    const motion = row.animate({ height: [`${from}px`, `${to}px`] }, { duration: QUESTION_GLIDE_MS, easing: GLIDE_EASING });
    const frame = () => {
      if (motion.playState !== 'running') return;
      follow();
      requestAnimationFrame(frame);
    };
    frame();
    motion.finished.then(follow, () => {});
  }

  // A question whose first line holds all of it has nothing to open.
  function toggleQuestion(bubble) {
    const open = bubble.classList.contains('open');
    const message = bubble.querySelector('.message');
    if (!open && message.scrollHeight <= message.clientHeight + 1) return;
    openQuestion(bubble, !open);
  }

  // The stuck question (its section scrolled under it) casts a shadow that sets it above the transcript. It pins only
  // while none of his other questions is in view: once the next one shows, it slides off and stays in its place.
  let lifted = null;
  let unpinning = null;
  function liftPinned() {
    const view = transcript.getBoundingClientRect();
    const hit = document.elementFromPoint(list.getBoundingClientRect().left + 1, view.top + 1);
    const section = hit && hit.closest('.turn');
    const heading = section && section.querySelector(':scope > .row.heading');
    const passed = Boolean(heading) && section.getBoundingClientRect().top < view.top - 1;
    const next = passed ? nextQuestion(section) : null;
    const crowded = Boolean(next) && next.getBoundingClientRect().top < view.bottom;
    // Set only on a change: DOMTokenList writes the attribute even when it holds the class already.
    if (heading && !passed && heading.classList.contains('unpinned')) heading.classList.remove('unpinned');
    if (crowded && heading === lifted) return slideOff(heading);
    if (unpinning) unpinning.cancel();
    unpinning = null;
    if (crowded && !heading.classList.contains('unpinned')) heading.classList.add('unpinned');
    const stuck = passed && !crowded ? heading : null;
    if (stuck === lifted) return;
    if (lifted) unlift(lifted);
    if (stuck) {
      const back = stuck.classList.contains('unpinned');
      stuck.classList.remove('unpinned');
      // The row keeps its height while its bubble shrinks or opens: changing it would move the exchange under the
      // reader, so the opened bubble lies over it instead.
      stuck.style.height = `${stuck.offsetHeight}px`;
      stuck.classList.add('stuck');
      if (back) stuck.animate(pinSlide(), { duration: PIN_SLIDE_MS, easing: GLIDE_EASING });
    }
    lifted = stuck;
  }

  function nextQuestion(section) {
    for (let next = section.nextElementSibling; next; next = next.nextElementSibling) {
      if (next.matches('.turn')) return next.querySelector(':scope > .row.heading');
    }
    return null;
  }

  const pinSlide = () => reducedMotion.matches
    ? { opacity: [0, 1] }
    : { opacity: [0, 1], transform: ['translateY(-100%)', 'none'] };

  function slideOff(row) {
    if (unpinning) return;
    unpinning = row.animate(pinSlide(), { duration: PIN_SLIDE_MS, easing: GLIDE_EASING, direction: 'reverse', fill: 'forwards' });
    const animation = unpinning;
    animation.finished.then(() => {
      animation.cancel();
      unpinning = null;
      row.classList.add('unpinned');
      unlift(row);
      if (lifted === row) lifted = null;
    }, () => {});
  }

  function unlift(row) {
    row.classList.remove('stuck');
    row.style.removeProperty('height');
    const bubble = row.querySelector('.bubble.open');
    if (bubble) openQuestion(bubble, false);
  }

  function copyCode(button) {
    const figure = button.closest('figure.code');
    const code = figure.querySelector('pre.source code') || figure.querySelector('pre code');
    post({ type: 'copy', text: code.textContent });
    button.classList.add('copied');
    clearTimeout(button.copiedTimer);
    button.copiedTimer = setTimeout(() => button.classList.remove('copied'), COPIED_MS);
  }

  // Swift `CodeBlock`: the check mark goes as soon as the pointer leaves the block. Captured: the event does not bubble.
  document.addEventListener('pointerleave', event => {
    const button = event.target instanceof Element && event.target.matches('figure.code') && event.target.querySelector('button.copy.copied');
    if (!button) return;
    clearTimeout(button.copiedTimer);
    button.classList.remove('copied');
  }, true);

  // ---- Effect: zoom and blur popup. Copy from here ----
  // Opens or closes the popup and its veil on one clock and one curve. Opening, the popup settles from `from` % of its
  // size to 100 %, unblurring `blur` px and fading in from 0, in `dur` ms on a slow-start curve (an ease-out jumped to
  // 20-45 % opacity in two frames). Closing, it grows back, blurs and fades in `out` ms, speeding up as it goes.
  async function zoomPop(pop, veil, open, { dur = 400, out = 250, from = 108, blur = 8 } = {}) {
    const shut = { opacity: 0, scale: from / 100, filter: `blur(${blur}px)` }, shown = { opacity: 1, scale: 1, filter: 'blur(0)' };
    const way = { duration: open ? dur : out, easing: open ? 'cubic-bezier(.4,0,.2,1)' : 'cubic-bezier(.4,0,1,1)', fill: 'both' };
    pop.classList.add('open');
    veil.classList.add('open');
    const moves = [veil.animate({ opacity: open ? [0, 1] : [1, 0] }, way), pop.animate(open ? [shut, shown] : [shown, shut], way)];
    // Held for the popup's first paint (its backdrop blur and content), else that paint eats the start of the zoom.
    if (open) { moves.forEach(m => m.pause()); await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))); moves.forEach(m => m.play()); }
    await Promise.all(moves.map(m => m.finished));
    if (!open) { pop.classList.remove('open'); veil.classList.remove('open'); }
    moves.forEach(m => m.cancel());
  }
  // ---- End of effect ----

  const imageHover = make('img', 'image-hover');
  imageHover.alt = '';
  imageHover.hidden = true;
  document.body.append(imageHover);
  let hoveredImage = null;

  function hideImageHover() {
    hoveredImage = null;
    imageHover.hidden = true;
  }

  function placeImageHover() {
    if (!hoveredImage?.isConnected || !imageHover.naturalWidth) return;
    const pill = hoveredImage.getBoundingClientRect();
    const gap = HOVER_PREVIEW_GAP_PX;
    imageHover.hidden = false;
    const { offsetWidth: width, offsetHeight: height } = imageHover;
    const above = pill.top - height - gap;
    const top = above >= gap ? above : pill.bottom + gap;
    const left = (pill.left + pill.right - width) / 2;
    imageHover.style.top = Math.max(gap, Math.min(top, innerHeight - height - gap)) + 'px';
    imageHover.style.left = Math.max(gap, Math.min(left, innerWidth - width - gap)) + 'px';
  }

  function imagePillAt(event) {
    if (event.target !== $('input')) return event.target.closest('.image-pill[data-src]');
    // Hit-test the marks through the textarea so clicks and selection still belong to the native editor.
    return [...document.querySelectorAll('.marks .image-token[data-src]')].find(pill =>
      [...pill.getClientRects()].some(box => event.clientX >= box.left && event.clientX <= box.right &&
        event.clientY >= box.top && event.clientY <= box.bottom));
  }

  imageHover.addEventListener('load', placeImageHover);
  document.addEventListener('pointermove', event => {
    if (event.pointerType === 'touch' || event.buttons || !$('preview').hidden) return;
    const pill = imagePillAt(event) || null;
    if (pill === hoveredImage) return;
    hideImageHover();
    if (!pill) return;
    hoveredImage = pill;
    const src = pill.dataset.src;
    if (imageHover.getAttribute('src') !== src) imageHover.src = src;
    if (imageHover.complete) placeImageHover();
  });
  document.addEventListener('pointerout', event => { if (!event.relatedTarget) hideImageHover(); });
  for (const event of ['pointerdown', 'keydown', 'scroll']) document.addEventListener(event, hideImageHover, true);
  for (const event of ['blur', 'resize']) window.addEventListener(event, hideImageHover);

  function preview(source) {
    hideImageHover();
    const overlay = $('preview');
    overlay.querySelector('img').src = source;
    // A close still running is dropped, or its end would hide the popup just opened.
    if (overlay.closing) overlay.getAnimations({ subtree: true }).forEach(motion => motion.cancel());
    overlay.closing = null;
    overlay.classList.remove('closing');
    overlay.hidden = false;
    zoomPop(overlay.querySelector('.glass'), overlay.querySelector('.veil'), true);
  }

  // The Swift `/preview`: the last picture of the conversation, false when there is none (the core says so).
  function previewLast() {
    for (let at = ids.length - 1; at >= 0; at--) {
      const row = data.get(ids[at]);
      if (!row || row.kind !== 'user') continue;
      const sources = row.items.flatMap(item => (item.content || [])
        .filter(part => part.type === 'pictures').flatMap(part => part.pictures.filter(picture => picture.src).map(picture => picture.src)));
      if (!sources.length) continue;
      preview(sources[sources.length - 1]);
      return true;
    }
    return false;
  }

  // Closing, it lets clicks through to the transcript, as Swift's: an image card clicked again during the fade opens it again.
  function closePreview() {
    const overlay = $('preview');
    if (overlay.closing) return;
    overlay.classList.add('closing');
    const closing = zoomPop(overlay.querySelector('.glass'), overlay.querySelector('.veil'), false).then(() => {
      if (overlay.closing !== closing) return;
      overlay.hidden = true;
      overlay.classList.remove('closing');
      overlay.closing = null;
    }, () => {});
    overlay.closing = closing;
  }

  document.addEventListener('click', event => {
    const link = event.target.closest('a[href]');
    // The whole header band copies, as Swift's: its other buttons (edit, run) keep their own clicks.
    const head = !event.target.closest('button:not(.copy)') && event.target.closest('figure.code > figcaption');
    const copy = head && head.querySelector('button.copy');
    const picture = event.target.closest('button.picture[data-src]');
    const shown = event.target.closest('.prose img[src^="vcx://image/"]');
    const question = event.target.closest('.row.heading.stuck .bubble, .bubble.long');
    if (link) {
      event.preventDefault();
      const id = link.dataset.sessionId;
      if (id) post({ type: 'focus', id, scroll: $('tasks')?.scrollTop ?? 0 });
      else post({ type: 'open', href: link.getAttribute('href') });
    } else if (copy) {
      copyCode(copy);
    } else if (picture) {
      preview(picture.dataset.src);
    } else if (shown) {
      preview(shown.getAttribute('src'));
    } else if (question && event.target.closest('.paste-attachment > summary') && !question.classList.contains('open')) {
      toggleQuestion(question);
    } else if (question && !event.target.closest('.paste-attachment') && !String(getSelection())) {
      toggleQuestion(question);
    } else if (event.target.closest('#preview')) {
      closePreview();
    } else if (event.target.closest('#latest')) {
      atEnd = true;
      slideNow(true);
      transcript.scrollTop = transcript.scrollHeight;
    }
  });
  document.addEventListener('keydown', event => {
    if (!window.vcxKeys.is(event, 'close')) return;
    const hovered = pointedWork?.isConnected && pointedWork.classList.contains('opened') ? pointedWork : null;
    if (!$('preview').hidden) {
      event.preventDefault();
      closePreview();
    } else if (hovered) {
      // Its own Escape: the turn goes on.
      event.preventDefault();
      delete hovered.dataset.hovered;
      glide(hovered, false);
    }
  }, true);
  // Back to latest shows once the reader has scrolled away from the end.
  transcript.addEventListener('scroll', () => {
    if (!reachedEnd() && reader()) atEnd = false;
    slideNow();
    $('latest').hidden = atEnd;
    liftPinned();
  }, { passive: true });
  transcript.addEventListener('wheel', () => {
    readerAt = performance.now();
    endDrift();
  }, { passive: true });
  transcript.addEventListener('pointerdown', () => {
    held = true;
    endDrift();
  });
  document.addEventListener('pointerup', () => {
    if (held) readerAt = performance.now();
    held = false;
  }, true);
  document.addEventListener('keydown', event => {
    if (SCROLL_KEYS.has(event.key) && !event.target.closest?.('input, textarea, [contenteditable]')) readerAt = performance.now();
  }, true);
  // Find landing on a match, or a live update putting back where he had scrolled.
  document.addEventListener('vcx:reading', () => {
    atEnd = false;
    readerAt = performance.now();
  });
  // As the Swift window did: a sent message brings the transcript to its end and keeps it there until the message's row
  // is drawn, and while the reader is at the end it stays there as the transcript shrinks (the composer growing as he
  // types) or its rows grow after they are drawn (streamed text, pictures): no Back to latest for either.
  // The chat holds still from Return until the row is drawn, then glides up to the new end as the message flies.
  document.addEventListener('vcx:sending', () => {
    endDrift();
    if (atEnd && !reducedMotion.matches) drift = { top: transcript.scrollTop, stop: null, timer: 0 };
  });
  document.addEventListener('vcx:sent', () => {
    sent = true;
    atEnd = true;
    toEnd();
    if (drift) drift.timer = setTimeout(glideToEnd, composer.FLIGHT_HOLD_MS);
  });

  // The end, or the drift's place on the way to it: past the end (the composer just shrank) the rows get room below.
  function toEnd() {
    if (!drift) return void (transcript.scrollTop = endTop());
    const past = Math.max(0, Math.ceil(drift.top - endTop()));
    list.style.marginBottom = past ? `${past}px` : '';
    transcript.scrollTop = drift.top;
  }

  function glideToEnd() {
    if (!drift || drift.stop) return;
    clearTimeout(drift.timer);
    drift.stop = composer.ride(share => {
      drift.top += (endTop() - drift.top) * share;
      toEnd();
    }, endDrift);
  }

  function endDrift() {
    if (!drift) return;
    clearTimeout(drift.timer);
    drift.stop?.();
    drift = null;
    list.style.marginBottom = '';
    if (atEnd) toEnd();
  }
  const follow = new ResizeObserver(() => {
    slideNow();
    if (atEnd) toEnd();
    else if (reachedEnd()) $('latest').hidden = true;
  });
  follow.observe(transcript);
  follow.observe($('rows'));

  function toggleDetails() {
    detailsOn = !detailsOn;
    for (const fold of list.querySelectorAll('details.work, details.action')) {
      fold.getAnimations().forEach(motion => motion.cancel());
      fold.classList.remove('gliding');
      if (detailsOn) openBody(fold);
      fold.open = detailsOn;
      fold.classList.toggle('opened', detailsOn);
    }
    return true;
  }

  // How far the rows still have to rise: a sent message flies to where its bubble will stand, not to where it is.
  // In whole pixels, as the transcript scrolls: a fraction landed it a pixel above its bubble.
  const toRise = () => drift ? Math.floor(endTop()) - transcript.scrollTop : 0;

  window.vcx = { receive, restyle, post, previewLast, toggleDetails, findable, reveal, nextTask, toRise, turnRows };
  // Read by the app before a live update, which turns details back on in the new page.
  Object.defineProperty(window.vcx, 'details', { get: () => detailsOn });
  post({ type: 'ready', contract: CONTRACT });
})();

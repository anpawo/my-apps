// The transcript: the session's state as it comes, drawn and followed.

import { $ } from './dom.js';
import { list, post, transcript } from './app/page.js';
import { questionText } from './app/prompts.js';
import { answerText, showSessionLinks } from './app/answers.js';
import { parts, spokenRows } from './app/sections.js';
import { arrange, sectionList, settle, slideNow } from './app/window.js';
import { liftPinned, toggleQuestion } from './app/pinned.js';
import { closePreview, hideImageHover, hoveredImage, preview } from './app/pictures.js';
import { drift, glideToEnd, reachedEnd, toEnd, toRise } from './app/scroll.js';
import { data, drawnFrom, live, rows, sectionNodes, shared, turnRows } from './app/state.js';
import { reopenDetails } from './app/counts.js';
import { detailsShown } from './app/turn-details.js';
import { chatSession, openChat } from './chrome/linked-chat.js';
import './app/work.js';

const CONTRACT = 1;
// How long a code block's copy button shows its check mark.
const COPIED_MS = 5000;

function order(next) {
  shared.ids = next;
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
  shared.meta = next;
}

function updateSessionSteps() {
  for (const id of window.vcxSessionSteps?.update(shared.ids, data, shared.meta.recordID || shared.meta.threadID) || []) drawnFrom.delete(id);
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
      if (fresh.length) next = shared.ids.concat(fresh);
    }
    const label = shared.meta.modelLabel;
    const record = shared.meta.recordID || shared.meta.threadID;
    const stepsChanged = next || changed.some(row => {
      const previous = data.get(row.id);
      return previous?.items.some(item => item.sessionTasks) || row.items.some((item, index) =>
        item.sessionTasks || (item.type === 'agentMessage' && item.id !== previous?.items[index]?.id));
    });
    for (const row of changed) data.set(row.id, row);
    if (next) order(next);
    if (message.meta) describe(message.meta);
    if (stepsChanged || (message.meta && record !== (shared.meta.recordID || shared.meta.threadID))) updateSessionSteps();
    // A debate names this session's own turns after its model.
    if (shared.meta.modelLabel !== label) for (const [id, row] of data) if (row.kind === 'debate') drawnFrom.delete(id);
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
  shared.atEnd = false;
  shared.readerAt = performance.now();
  const node = sectionNodes.get(sectionList[at].id);
  transcript.scrollTop += node.getBoundingClientRect().top - transcript.getBoundingClientRect().top;
  slideNow();
  $('latest').hidden = shared.atEnd;
}

// Applied at once, with no requestAnimationFrame: a window that is hidden or covered gets no frames.
function receive(message) {
  if (message.type === 'tasks') showSessionLinks((message.entries || []).filter(entry => !entry.elsewhere));
  // A draft saved as he types comes back as a patch with no rows: it must not pull a reader near the end down to it.
  const redraws = message.type === 'full' || Boolean(message.rows || message.order);
  const pinned = shared.sent || (redraws && shared.atEnd);
  const before = data.size;
  shared.entering = true;
  shared.pinning = pinned;
  apply(message);
  if (hoveredImage && !hoveredImage.isConnected) hideImageHover();
  shared.entering = false;
  shared.pinning = false;
  if (data.size > before) shared.sent = false;
  const empty = $('empty');
  const hasRows = data.size > 0;
  if (empty.hidden !== hasRows) empty.hidden = hasRows;
  if (window.vcxFind) vcxFind.refresh();
  if (window.vcxQuestions) vcxQuestions.receive(message, shared.meta);
  settle();
  if (pinned) {
    if (drift && data.size > before) glideToEnd();
    toEnd();
  }
  if (!shared.atEnd) reachedEnd();
  const latest = $('latest');
  if (latest.hidden !== shared.atEnd) latest.hidden = shared.atEnd;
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

function copyCode(button) {
  const figure = button.closest('figure.code');
  const code = figure.querySelector('pre.source code') || figure.querySelector('pre code');
  post({ type: 'copy', text: code.textContent });
  button.classList.add('copied');
  clearTimeout(button.copiedTimer);
  button.copiedTimer = setTimeout(() => button.classList.remove('copied'), COPIED_MS);
}

// The check mark goes as soon as the pointer leaves the block. Captured: the event does not bubble.
document.addEventListener('pointerleave', event => {
  const button = event.target instanceof Element && event.target.matches('figure.code') && event.target.querySelector('button.copy.copied');
  if (!button) return;
  clearTimeout(button.copiedTimer);
  button.classList.remove('copied');
}, true);

document.addEventListener('click', event => {
  const link = event.target.closest('a[href]');
  // The whole header band copies; its other buttons (edit, run) keep their own clicks.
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
    shared.atEnd = true;
    slideNow(true);
    transcript.scrollTop = transcript.scrollHeight;
  }
});

window.vcx = { receive, restyle, post, findable, reveal, toRise, turnRows };
// What a live update carries to the new build's page with the scroll (`vcx-app/src/scroll.rs`): the popups open,
// opened again once, when the rows they need are drawn.
let popupsCarried = false;
window.vcxPopups = {
  state: () => ({ find: window.vcxFind?.openQuery ?? null, chat: chatSession(), details: detailsShown() }),
  restore(state) {
    if (popupsCarried || !state) return;
    popupsCarried = true;
    if (state.find !== null) window.vcxFind?.show(state.find);
    if (state.chat) openChat(state.chat);
    if (state.details) reopenDetails(state.details.id, state.details.kind);
  },
};
// Once every script of the page has run: the state this asks for also goes through chrome.js and todos.js.
document.addEventListener('DOMContentLoaded', () => post({ type: 'ready', contract: CONTRACT }));

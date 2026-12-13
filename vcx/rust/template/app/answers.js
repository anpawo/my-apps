// An answer's text, its speaker and the sessions it links to.

import { make } from '../dom.js';
import { list } from './page.js';
import { drawing } from './rows.js';
import { data, shared } from './state.js';

const SESSION_ID = /\b[\da-f]{8}(?:-(?:[\da-f]{4}-){3}[\da-f]{12})?\b/gi;
let sessionIds = new Map();
const NEXT_TASK = 'Next task';
const SPARKLE = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 2c.6 5.2 4.8 9.4 10 10-5.2.6-9.4 4.8-10 10-.6-5.2-4.8-9.4-10-10 5.2-.6 9.4-4.8 10-10z"/></svg>';
// The HTML each answer and each of its blocks was drawn from: chart.js may resize an iframe.
const sources = new WeakMap();
// The text find.js searches in an answer not drawn, from its HTML.
const answerTexts = new WeakMap();

// An answer keeps its own ending; one that asks nothing is followed by its next task's question, marked as the task's.
function answerHtml(item) {
  const task = item.endedTurn && window.vcxSessionSteps?.task(item.id);
  if (!task || /<p class="answer (next|waiting)">/.test(item.html)) return item.html;
  const band = make('p', 'answer task');
  band.append(make('span', 'task-label', task.question ? `${NEXT_TASK}: ${task.title}` : NEXT_TASK), task.question || task.title);
  return item.html + band.outerHTML;
}

// The next task under the last answer, as its band says it: what `/r` quotes above his reply.
export function nextTask() {
  for (let index = shared.ids.length - 1; index >= 0; index--) {
    const row = data.get(shared.ids[index]);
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

export const providerName = item => item.provider || shared.meta.providerLabel || 'Assistant';

export function nameLabel(name) {
  const label = make('p', 'label');
  label.innerHTML = SPARKLE;
  label.append(make('span', 'provider', name));
  return label;
}

// A streamed answer is redrawn in place: its unchanged blocks stay, so a chart frame in it is not loaded again.
export function answerItem(item) {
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

export function linkSessions(prose) {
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

export function showSessionLinks(entries) {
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

export function answerText(item) {
  const html = answerHtml(item);
  const cached = answerTexts.get(item);
  if (cached?.html === html) return cached.text;
  const fresh = document.createElement('template');
  fresh.innerHTML = html;
  const text = fresh.content.textContent;
  answerTexts.set(item, { html, text });
  return text;
}

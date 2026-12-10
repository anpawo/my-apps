'use strict';
// The todo button at the top of the window: the phone's open todos that name this window's project (`todos.rs`), and a
// new one typed after its plus. As his "Settings widen and cascade on hover" template (settings-expand): a box showing
// its icon, its name and its count alone widens and drops its rows under the pointer, and folds back once the pointer
// leaves, unless a todo is being typed.
(() => {
  const DAY_MS = 24 * 60 * 60 * 1000;
  const MONTH_DAY = new Intl.DateTimeFormat('en-GB', { day: 'numeric', month: 'short' });
  const HOUR = new Intl.DateTimeFormat('en-GB', { hour: '2-digit', minute: '2-digit' });
  const ICON = '<svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="5" width="6" height="6" rx="1"/><path d="m3 17 2 2 4-4M13 6h8M13 12h8M13 18h8"/></svg>';
  const PLUS = '<svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14M12 5v14"/></svg>';
  const post = message => window.vcx?.post(message);

  const root = document.createElement('div');
  root.id = 'todos';
  root.hidden = true;
  root.innerHTML = `<div class="fold"><div class="fold-head">${ICON}<span class="name">Todos</span><span class="count"></span>`
    + `<button type="button" class="plus" aria-label="Add a todo">${PLUS}</button></div>`
    + '<div class="fold-body"><div><form class="add" hidden><input type="text" placeholder="New todo" aria-label="New todo" autocomplete="off" spellcheck="true"></form>'
    + '<ul class="list"></ul><p class="none" hidden></p><p class="error" role="status" hidden></p></div></div></div>';
  document.body.append(root);
  const $ = selector => root.querySelector(selector);
  const form = $('.add'), input = $('.add input');
  let cwd = '';
  let adding = false;

  const open = on => {
    root.classList.toggle('open', on);
    if (on) post({ type: 'todos', cwd });
  };
  root.addEventListener('pointerenter', () => open(true));
  root.addEventListener('pointerleave', () => !adding && !form.contains(document.activeElement) && open(false));

  $('.plus').addEventListener('click', () => {
    open(true);
    form.hidden = false;
    input.focus();
  });
  const stopTyping = () => {
    form.hidden = true;
    input.value = '';
    input.blur();
    if (!root.matches(':hover')) open(false);
  };
  input.addEventListener('keydown', event => {
    if (event.key !== 'Escape') return;
    event.preventDefault();
    event.stopPropagation();
    stopTyping();
  });
  input.addEventListener('blur', () => !input.value.trim() && !adding && stopTyping());
  form.addEventListener('submit', event => {
    event.preventDefault();
    const text = input.value.trim();
    if (!text || adding) return;
    adding = true;
    input.disabled = true;
    post({ type: 'todoAdd', cwd, text });
  });

  function due(item) {
    if (!item.due) return null;
    const at = new Date(item.due), today = new Date();
    today.setHours(0, 0, 0, 0);
    const day = new Date(at);
    day.setHours(0, 0, 0, 0);
    const days = Math.round((day - today) / DAY_MS);
    const words = days === 0 ? 'today' : days === 1 ? 'tomorrow' : MONTH_DAY.format(at);
    return { words: item.allDay ? words : `${words} ${HOUR.format(at)}`, tone: days < 0 ? 'late' : days === 0 ? 'today' : '' };
  }

  function take(message) {
    if (message.meta && (message.meta.cwd || '') !== cwd) {
      cwd = message.meta.cwd || '';
      post({ type: 'todos', cwd });
    }
    if (message.type !== 'todos') return;
    root.hidden = !message.project;
    if (!message.project) return;
    const items = message.items || [];
    $('.name').textContent = `${message.project} todos`;
    $('.count').textContent = items.length ? String(items.length) : '';
    $('.list').replaceChildren(...items.map(item => {
      const row = document.createElement('li');
      row.dataset.id = item.id;
      const text = document.createElement('span');
      text.className = 'text';
      text.textContent = item.text;
      text.title = item.text;
      row.append(text);
      const when = due(item);
      if (when) {
        const tag = document.createElement('span');
        tag.className = 'due';
        if (when.tone) tag.dataset.tone = when.tone;
        tag.textContent = when.words;
        row.append(tag);
      }
      return row;
    }));
    $('.none').hidden = items.length > 0;
    $('.none').textContent = `No open todo names ${message.project}`;
    $('.error').hidden = !message.error;
    $('.error').textContent = message.error || '';
    if (adding) {
      adding = false;
      input.disabled = false;
      if (!message.error) stopTyping();
      else input.focus();
    }
  }

  const inner = window.vcx.receive;
  window.vcx.receive = message => {
    take(message);
    inner(message);
  };
  window.vcxTodos = {
    dump: () => ({
      hidden: root.hidden, open: root.classList.contains('open'), name: $('.name').textContent, count: $('.count').textContent,
      items: [...root.querySelectorAll('.list li')].map(row => ({ text: row.querySelector('.text').textContent, due: row.querySelector('.due')?.textContent ?? null })),
      none: $('.none').hidden ? null : $('.none').textContent, error: $('.error').hidden ? null : $('.error').textContent, typing: !form.hidden,
    }),
  };
})();

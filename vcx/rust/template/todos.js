'use strict';
// The Todos panel under Tasks: the open items of this window project's TODO.md (`todos.rs`), drawn as the session tasks
// are, and a new one typed after the plus in its title. Hidden while the window is in no project, Tasks
// then taking the whole column.
(() => {
  // How often an open window reads its TODO.md again, so an item an agent writes or ticks shows without a click.
  const REFRESH_MS = 10 * 1000;
  const post = message => window.vcx?.post(message);
  const $ = id => document.getElementById(id);
  const panel = $('todos'), list = $('todos-list'), form = $('todos-new'), input = form.querySelector('input');
  let cwd = '';
  let adding = false;

  const ask = () => cwd && post({ type: 'todos', cwd });
  setInterval(() => !document.hidden && ask(), REFRESH_MS);
  document.addEventListener('visibilitychange', () => !document.hidden && ask());

  $('todos-add').addEventListener('click', () => {
    form.hidden = false;
    input.focus();
  });
  const stopTyping = () => {
    form.hidden = true;
    input.value = '';
    input.blur();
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

  function row(item) {
    const node = document.createElement('li');
    node.dataset.id = item.id;
    const text = document.createElement('span');
    text.textContent = item.text;
    text.title = item.text;
    node.append(text);
    return node;
  }

  function take(message) {
    if (message.meta && (message.meta.cwd || '') !== cwd) {
      cwd = message.meta.cwd || '';
      ask();
    }
    if (message.type !== 'todos') return;
    panel.hidden = !message.project;
    if (!message.project) return;
    const items = message.items || [];
    list.replaceChildren(...items.map(row));
    list.hidden = !items.length;
    $('todos-count').textContent = items.length ? String(items.length) : '';
    $('todos-empty').hidden = items.length > 0;
    $('todos-empty').textContent = `No open todo in ${message.project}'s TODO.md`;
    $('todos-heading').title = message.file || '';
    $('todos-error').hidden = !message.error;
    $('todos-error').textContent = message.error || '';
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
      hidden: panel.hidden, count: $('todos-count').textContent,
      items: [...list.querySelectorAll('li')].map(node => node.querySelector('span').textContent),
      none: $('todos-empty').hidden ? null : $('todos-empty').textContent, error: $('todos-error').hidden ? null : $('todos-error').textContent, typing: !form.hidden,
    }),
  };
})();

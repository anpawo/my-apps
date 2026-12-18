'use strict';
// The Todos panel under Tasks: the open items of this window project's TODO.md (`todos.rs`), drawn as the session tasks
// are, and a new one typed after the plus in its title. Always shown: a window in no project says so, without the plus.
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
    node.append(text);
    return node;
  }

  // A row cut by the panel's width widens leftwards under the pointer, out over the conversation, until its text shows
  // whole: a copy of it laid over the row, since the panel clips what leaves it.
  const PEEK_MARGIN = 16;
  // The width's transition in todos.css, after which a closing copy goes.
  const PEEK_CLOSE_MS = 250;
  const still = matchMedia('(prefers-reduced-motion: reduce)');
  const peek = document.createElement('div');
  peek.id = 'todos-peek';
  peek.hidden = true;
  document.body.append(peek);
  let peeked = null;

  function open(node) {
    const text = node.querySelector('span');
    if (node === peeked) return;
    if (text.scrollWidth <= text.clientWidth) return close();
    peeked = node;
    const box = node.getBoundingClientRect();
    peek.textContent = text.textContent;
    Object.assign(peek.style, { top: `${box.top}px`, right: `${innerWidth - box.right}px`, width: 'max-content', minHeight: `${box.height}px` });
    peek.classList.remove('wrap', 'open');
    peek.hidden = false;
    const room = box.right - PEEK_MARGIN;
    // Rounded up: offsetWidth rounds a fractional text width down, and the last letters fell to the ellipsis.
    const natural = Math.ceil(peek.getBoundingClientRect().width) + 1;
    const full = Math.min(natural, room);
    peek.classList.toggle('long', natural > room);
    peek.style.width = `${box.width}px`;
    peek.getBoundingClientRect();
    peek.classList.add('open');
    peek.style.width = `${full}px`;
    if (still.matches) peek.classList.toggle('wrap', peek.classList.contains('long'));
  }
  function close() {
    if (!peeked) return;
    peek.style.width = `${peeked.getBoundingClientRect().width}px`;
    peek.classList.remove('open', 'wrap');
    peeked = null;
    setTimeout(() => peeked || (peek.hidden = true), still.matches ? 0 : PEEK_CLOSE_MS);
  }
  peek.addEventListener('transitionend', event => {
    if (event.propertyName === 'width' && peeked && peek.classList.contains('long')) peek.classList.add('wrap');
  });
  list.addEventListener('pointerover', event => {
    const node = event.target.closest('li');
    if (node) open(node);
  });
  list.addEventListener('pointerleave', close);
  list.addEventListener('scroll', () => {
    close();
    peek.hidden = true;
  });

  function take(message) {
    if (message.meta && (message.meta.cwd || '') !== cwd) {
      cwd = message.meta.cwd || '';
      ask();
    }
    if (message.type !== 'todos') return;
    const items = message.project ? message.items || [] : [];
    $('todos-add').hidden = !message.project;
    if (!message.project) stopTyping();
    if (peeked) {
      peeked = null;
      peek.hidden = true;
    }
    list.replaceChildren(...items.map(row));
    list.hidden = !items.length;
    $('todos-count').textContent = items.length ? String(items.length) : '';
    $('todos-empty').hidden = items.length > 0;
    $('todos-empty').textContent = message.project ? `No open todo in ${message.project}'s TODO.md` : 'This window is in no project';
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
      peek: peek.hidden ? null : { text: peek.textContent, box: peek.getBoundingClientRect().toJSON() },
      none: $('todos-empty').hidden ? null : $('todos-empty').textContent, error: $('todos-error').hidden ? null : $('todos-error').textContent, typing: !form.hidden,
    }),
  };
})();

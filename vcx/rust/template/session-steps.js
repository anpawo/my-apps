(() => {
  const list = document.getElementById('session-steps-list');
  const empty = document.getElementById('session-steps-empty');
  const count = document.getElementById('session-steps-count');
  const nodes = new Map();
  let storageKey;
  let deleted = new Set();
  let nextByAnswer = new Map();
  let shown = [];

  function taskNode(id) {
    const node = document.createElement('li');
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = '×';
    node.append(document.createElement('span'), button);
    button.addEventListener('keydown', event => {
      if (event.key === 'Enter' || event.key === ' ') event.stopPropagation();
    });
    button.addEventListener('click', () => {
      deleted.add(id);
      if (storageKey) {
        try { localStorage.setItem(storageKey, JSON.stringify([...deleted])); } catch {}
      }
      document.dispatchEvent(new Event('vcx:task-deleted'));
    });
    return node;
  }

  function update(order, rows, record) {
    const key = record ? 'vcx.session-tasks.deleted.' + record : null;
    if (key !== storageKey) {
      storageKey = key;
      deleted = new Set();
      if (key) {
        try { deleted = new Set(JSON.parse(localStorage.getItem(key))); } catch {}
      }
    }
    const steps = new Map();
    const pending = new Set();
    const next = new Map();
    const changed = new Set();
    for (const id of order) {
      for (const item of rows.get(id)?.items || []) {
        for (const step of item.sessionTasks || []) {
          if (deleted.has(step.id)) continue;
          if (step.status === 'removed') {
            steps.delete(step.id);
            pending.delete(step.id);
            continue;
          }
          steps.set(step.id, step);
          if (step.status === 'done') pending.delete(step.id);
          else pending.add(step.id);
        }
        if (item.type !== 'agentMessage') continue;
        const open = steps.get(pending.values().next().value);
        if (open) next.set(item.id, open);
        if (open?.title !== nextByAnswer.get(item.id)?.title || open?.next !== nextByAnswer.get(item.id)?.next) changed.add(id);
      }
    }
    nextByAnswer = next;
    for (const [id, node] of nodes) {
      if (steps.has(id)) continue;
      node.remove();
      nodes.delete(id);
    }
    let position = list.firstElementChild;
    const ordered = [...steps].sort(([, a], [, b]) => Number(a.status === 'done') - Number(b.status === 'done'));
    shown = ordered.map(([, step]) => step);
    for (const [id, step] of ordered) {
      let node = nodes.get(id);
      if (!node) {
        node = taskNode(id);
        nodes.set(id, node);
      }
      const [title, button] = node.children;
      const done = step.status === 'done';
      if (node.dataset.status !== step.status) node.dataset.status = step.status;
      if (title.textContent !== step.title) title.textContent = step.title;
      const label = `Delete task: ${step.title} (${done ? 'done' : 'to do'})`;
      if (button.getAttribute('aria-label') !== label) button.setAttribute('aria-label', label);
      if (node !== position) list.insertBefore(node, position);
      position = node.nextElementSibling;
    }
    empty.hidden = steps.size > 0;
    const total = steps.size ? String(pending.size) : '';
    if (count.textContent !== total) count.textContent = total;
    list.hidden = !empty.hidden;
    return changed;
  }

  // What `vcx --tasks` prints: the list as drawn, each linked task under the id its own session gave it.
  function tasks() {
    return shown.map(({ id, title, status, next, source }) => ({
      id: source ? id.slice(source.sessionId.length + 1) : id, title, status, next: next ?? null, source: source ?? null,
    }));
  }

  // The next task, the first one open when answer `id` came, which its band shows under that answer.
  function task(id) {
    const open = nextByAnswer.get(id);
    return open && { title: open.title, question: open.next || null };
  }

  window.vcxSessionSteps = { update, task, tasks };
})();

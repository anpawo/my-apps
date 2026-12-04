(() => {
  const list = document.getElementById('session-steps-list');
  const empty = document.getElementById('session-steps-empty');
  const count = document.getElementById('session-steps-count');
  const nodes = new Map();
  let storageKey;
  let deleted = new Set();
  let nextByAnswer = new Map();

  function taskNode(id) {
    const node = document.createElement('li');
    const button = document.createElement('button');
    button.type = 'button';
    const icon = document.createElement('span');
    icon.setAttribute('aria-hidden', 'true');
    button.append(icon, document.createElement('span'));
    node.append(button);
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
          steps.set(step.id, step);
          if (step.status === 'done') pending.delete(step.id);
          else pending.add(step.id);
        }
        if (item.type !== 'agentMessage') continue;
        const title = steps.get(pending.values().next().value)?.title;
        if (title) next.set(item.id, title);
        if (title !== nextByAnswer.get(item.id)) changed.add(id);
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
    for (const [id, step] of ordered) {
      let node = nodes.get(id);
      if (!node) {
        node = taskNode(id);
        nodes.set(id, node);
      }
      const button = node.firstChild;
      const done = step.status === 'done';
      if (node.dataset.status !== step.status) {
        node.dataset.status = step.status;
        button.firstChild.textContent = done ? '✓' : '○';
      }
      if (button.lastChild.textContent !== step.title) button.lastChild.textContent = step.title;
      const label = `Delete task: ${step.title} (${done ? 'done' : 'to do'})`;
      if (button.getAttribute('aria-label') !== label) button.setAttribute('aria-label', label);
      if (node !== position) list.insertBefore(node, position);
      position = node.nextElementSibling;
    }
    empty.hidden = steps.size > 0;
    count.hidden = !empty.hidden;
    const total = `To do ${pending.size} · Done ${steps.size - pending.size}`;
    if (count.textContent !== total) count.textContent = total;
    list.hidden = !empty.hidden;
    return changed;
  }

  window.vcxSessionSteps = { update, next: id => nextByAnswer.get(id) };
})();

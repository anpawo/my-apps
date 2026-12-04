(() => {
  const list = document.getElementById('session-steps-list');
  const empty = document.getElementById('session-steps-empty');
  const nodes = new Map();
  let blockedAnswers = new Set();

  function update(order, rows) {
    const steps = new Map();
    const pending = new Set();
    const blocked = new Set();
    const changed = new Set();
    for (const id of order) {
      for (const item of rows.get(id)?.items || []) {
        for (const step of item.sessionTasks || []) {
          steps.set(step.id, step);
          if (step.status === 'done') pending.delete(step.id);
          else pending.add(step.id);
        }
        if (item.type !== 'agentMessage') continue;
        if (pending.size) blocked.add(item.id);
        if (blocked.has(item.id) !== blockedAnswers.has(item.id)) changed.add(id);
      }
    }
    blockedAnswers = blocked;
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
        node = document.createElement('li');
        const icon = document.createElement('span');
        icon.setAttribute('aria-hidden', 'true');
        node.append(icon, document.createElement('span'));
        nodes.set(id, node);
      }
      const done = step.status === 'done';
      if (node.dataset.status !== step.status) {
        node.dataset.status = step.status;
        node.firstChild.textContent = done ? '✓' : '○';
      }
      if (node.lastChild.textContent !== step.title) node.lastChild.textContent = step.title;
      const label = `${done ? 'Done' : 'To do'}: ${step.title}`;
      if (node.getAttribute('aria-label') !== label) node.setAttribute('aria-label', label);
      if (node !== position) list.insertBefore(node, position);
      position = node.nextElementSibling;
    }
    empty.hidden = steps.size > 0;
    list.hidden = !empty.hidden;
    return changed;
  }

  window.vcxSessionSteps = { update, withholdDone: id => blockedAnswers.has(id) };
})();

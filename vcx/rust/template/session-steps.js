(() => {
  const list = document.getElementById('session-steps-list');
  const empty = document.getElementById('session-steps-empty');
  const nodes = new Map();

  function update(order, rows) {
    const steps = new Map();
    for (const id of order) {
      for (const item of rows.get(id)?.items || []) {
        for (const step of item.sessionTasks || []) steps.set(step.id, step);
      }
    }
    for (const [id, node] of nodes) {
      if (steps.has(id)) continue;
      node.remove();
      nodes.delete(id);
    }
    let position = list.firstElementChild;
    for (const [id, step] of steps) {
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
  }

  window.vcxSessionSteps = { update };
})();

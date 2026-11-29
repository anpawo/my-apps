function renderMarkdown(source) {
  const content = document.getElementById('content');
  content.innerHTML = DOMPurify.sanitize(marked.parse(source, { gfm: true }), { USE_PROFILES: { html: true } });
  fitTables();
}

// A table wider than the page is scaled down whole rather than breaking its words letter by letter.
function fitTables() {
  for (const table of document.querySelectorAll('#content table')) {
    table.style.zoom = '';
    table.style.width = '';
    const parent = table.parentElement;
    const style = getComputedStyle(parent);
    const available = parent.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
    const natural = table.getBoundingClientRect().width;
    if (natural <= available) continue;
    // Pinned, or the zoomed table would grow back into the room the zoom frees.
    table.style.width = `${natural}px`;
    // Text does not shrink exactly with the zoom, so a few passes close the gap.
    let scale = available / natural;
    for (let pass = 0; pass < FIT_PASSES; pass++) {
      table.style.zoom = scale;
      const shown = table.getBoundingClientRect().width;
      if (shown <= available) break;
      scale *= available / shown;
    }
  }
}

const FIT_PASSES = 4;

window.addEventListener('resize', fitTables);

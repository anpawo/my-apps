// What every part of the page reaches and builds elements with.

export const $ = id => document.getElementById(id);

export function make(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

// The first line of a message's text, as the status line and the step notes show it.
export function firstLine(html) {
  const parsed = document.createElement('template');
  parsed.innerHTML = html;
  const block = [...parsed.content.children].find(node => node.textContent.trim());
  return block ? block.textContent.trim().split('\n')[0].trim() : '';
}

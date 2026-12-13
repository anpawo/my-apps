// A prompt sent, and the ones already sent recalled with the arrows.

import { input, post } from './layout.js';
import { imageChipToken, imageToken, message, pieces, putBackDraft, save, setText } from './text.js';
import { blocked, refresh } from './drawing.js';
import { closePalette, updatePalette } from './palette.js';
import { prepareFlight } from './flight.js';
import { chips, prompts, REPLY_COMMAND, shared } from './state.js';

// `/attach <image path>` runs in the window: the picture becomes a chip in the draft, never a message.
const ATTACH_COMMAND = /^\/attach(?:\s+([\s\S]*))?$/;
let promptOrder = [];

function quoted(task, answer) {
  return `> ${task.label}\n> ${task.text}\n\n${answer}`;
}

export function submit() {
  const { text: typed, images } = message();
  if (!typed && images.length === 0) return;
  const reply = typed.match(REPLY_COMMAND);
  const task = reply && window.vcx?.nextTask?.();
  // With no answer yet, or no task to quote, it waits in the composer, where its row says what it answers.
  if (reply && !reply[1]) return setText('/r ');
  if (reply && !task) return updatePalette();
  const text = reply ? quoted(task, reply[1]) : typed;
  const attaching = images.length === 0 && text.match(ATTACH_COMMAND);
  if (attaching) {
    post({ type: 'attachPath', path: attaching[1] || '' });
    closePalette();
    return setText('');
  }
  // An open question card (questions.js) takes the typed text as its answer instead of a new message.
  const answered = Boolean(window.vcxQuestions?.open && text && images.length === 0 && window.vcxQuestions.reply(text));
  if (!answered) {
    // The worker says why with a notice, and the draft and the edited blocks stay.
    if (blocked()) return post({ type: 'send', text, images, draft: pieces(), generation: shared.generation });
    const edited = window.vcxCodeEdits?.attach(text) ?? text;
    const sending = window.vcxDrafts?.attach(edited) ?? edited;
    post({ type: 'send', text: sending, images, draft: pieces(), generation: shared.generation });
    prepareFlight(sending, images);
  }
  // Before the composer shrinks: the transcript notes where it stands.
  document.dispatchEvent(new CustomEvent('vcx:sending'));
  clearTimeout(shared.saveTimer);
  shared.saveTimer = 0;
  chips.clear();
  shared.history = null;
  input.value = '';
  shared.generation += 1;
  closePalette();
  // The empty composer shrinks at once, so the bubble's place is measured with the composer at its final size.
  refresh(true);
  if (typed.startsWith('/')) putBackDraft();
  document.dispatchEvent(new CustomEvent('vcx:sent'));
}

// Up arrow on an empty composer brings back the prompts sent before, newest first; Down goes forward again.
// `withdraws` and `recalls`: which of the two shortcuts the key is, as each has keys of its own.
export function recall(direction, withdraws = true, recalls = true) {
  const sent = promptOrder.map(id => prompts.get(id)).filter(Boolean);
  if ((shared.history === null && (input.value !== '' || direction > 0)) || sent.length === 0) return false;
  const index = Math.max(0, Math.min(sent.length, (shared.history ?? sent.length) + direction));
  const prompt = sent[index];
  const withdraw = withdraws && shared.history === null && prompt?.queued;
  if (!withdraw && !recalls) return false;
  chips.clear();
  let text = prompt ? prompt.text : '';
  (prompt ? prompt.images : []).forEach((path, place) => {
    const label = imageToken(place + 1);
    const token = imageChipToken(place + 1);
    chips.set(token, { kind: 'image', path, number: place + 1, preview: prompt.pictures[place]?.src });
    text = text.includes(label) ? text.replaceAll(label, token) : text + token;
  });
  setText(text);
  shared.history = !withdraw && index < sent.length ? index : null;
  if (withdraw) {
    save();
    post({ type: 'unsend', id: prompt.id });
  }
  return true;
}

function noteRow(row) {
  if (row.kind !== 'user') return;
  const item = (row.items || []).find(piece => piece.type === 'userMessage');
  if (item) prompts.set(row.id, {
    id: item.id, queued: item.queued, text: item.text || '', images: item.images || [],
    pictures: (item.content || []).flatMap(part => part.pictures || []),
  });
}

export function track(message) {
  if (message.type === 'full') prompts.clear();
  for (const row of message.rows || []) noteRow(row);
  if (message.type === 'full') promptOrder = (message.rows || []).map(row => row.id);
  else if (message.order) promptOrder = message.order;
  else for (const row of message.rows || []) if (!promptOrder.includes(row.id)) promptOrder.push(row.id);
  promptOrder = promptOrder.filter(id => prompts.has(id));
}

// The composer: what is typed and attached before a message is sent. Attachments sit in the text as tokens
// ("[Image #1]", "[Paste #1]", "@src/main.rs") that the native undo stack keeps, and show as chips above it.

import { $ } from './dom.js';
import { form, input, marks, post } from './composer/layout.js';
import { applying, edited, flushDraft, putBackDraft, replace, restore, setText, showCommands } from './composer/text.js';
import { blocked, dimSend, refresh } from './composer/drawing.js';
import { commandAt } from './composer/commands.js';
import { choose, closePalette, enterInPalette, filesArrived, move, updatePalette } from './composer/palette.js';
import { recall, submit, track } from './composer/sending.js';
import { attach, deleteAttachmentAfter, deleteAttachmentBefore, paste, stepOverAttachments, unfold } from './composer/attachments.js';
import { flight, land, ride } from './composer/flight.js';
import { FLIGHT_HOLD_MS, palette, RESUME_COMMAND, shared } from './composer/state.js';
import './composer/pills.js';

// The one new-line shortcut the text area carries out by itself; any other is typed in for it.
const NATIVE_NEW_LINE = 'shift+enter';

function keydown(event) {
  shared.canRestoreSelection = false;
  shared.pointing = false;
  // Keys pressed while an input method composes belong to it: Return confirms the character, it does not send.
  if (event.isComposing || event.keyCode === 229) return;
  const listed = Boolean(palette.kind), is = id => window.vcxKeys.is(event, id);
  const commanded = event.metaKey || event.ctrlKey, bare = !commanded && !event.shiftKey && !event.altKey;
  const handled = (() => {
    if (is('sendNow') && input.value === '' && shared.meta.busy) return post({ type: 'sendNow' }), true;
    if (is('newline')) return window.vcxKeys.combo(event) === NATIVE_NEW_LINE ? false : (replace(input.selectionStart, input.selectionEnd, '\n'), true);
    if (is('send')) return listed ? enterInPalette() : submit(), true;
    if (listed && is('complete')) return choose(palette.options[palette.selected]), true;
    if (!listed && is('expandPaste')) return unfold();
    if (listed && bare && ['ArrowUp', 'ArrowDown'].includes(event.key)) return move(event.key === 'ArrowUp' ? -1 : 1), true;
    if (listed && is('close')) {
      palette.dismissed = palette.key;
      closePalette();
      putBackDraft();
      return true;
    }
    const withdraws = is('withdraw'), recalls = is('recallPrevious');
    if (withdraws || recalls) return recall(-1, withdraws, recalls);
    if (is('recallNext')) return recall(1);
    // A Return no shortcut names does nothing, where the text area would break the line.
    if (event.key === 'Enter') return true;
    if (event.key === 'Delete' && event.altKey && !commanded) return deleteAttachmentAfter();
    return event.key === 'Backspace' && !commanded && deleteAttachmentBefore(event.altKey);
  })();
  if (handled) event.preventDefault();
}

function describe(next) {
  shared.meta = next || {};
  // Stop takes the send button's place during a turn; Return still queues the next prompt.
  $('stop').hidden = !shared.meta.busy;
  $('send').hidden = Boolean(shared.meta.busy);
  dimSend();
  // A search with no match yet has closed the list; its answer opens it again.
  if (palette.kind === 'command' || RESUME_COMMAND.test(commandAt()?.query || '')) updatePalette();
}

// Another window of the same session wrote a newer draft; one with no generation only fills an empty composer.
function takeDraft(draft, theirs, full) {
  if (!Array.isArray(draft)) return;
  if (typeof theirs === 'number' ? theirs <= shared.generation : !full || input.value !== '' || draft.length === 0) return;
  if (typeof theirs === 'number') shared.generation = theirs;
  shared.savedDraft = null;
  input.value = restore(draft);
  shared.history = null;
  refresh();
}

// The transcript can need several redraws to restore its scroll. Restore the caret once, before the user moves it.
function restoreSelection(selection, draftLength) {
  if (!shared.canRestoreSelection || !Array.isArray(selection) || (draftLength != null && draftLength !== input.value.length)) return;
  const [start, end] = selection;
  if (end > input.value.length) return;
  shared.canRestoreSelection = false;
  input.setSelectionRange(start, end);
}

function receive(message) {
  window.vcxRun?.receive(message);
  window.vcxDrafts?.receive(message);
  if (message.type === 'full' || message.type === 'patch') {
    track(message);
    // After app.js has drawn the rows of this message, before the page paints them.
    if (flight) queueMicrotask(land);
    if (message.meta) describe(message.meta);
    takeDraft(message.draft, message.draftGeneration, message.type === 'full');
  } else if (message.type === 'files') filesArrived(message);
  else if (message.type === 'attach') attach(message.items);
  else if (message.type === 'commandQuery') {
    // The model picker above its chip already shows the menu a provider switch answers.
    if (document.querySelector('#popover:not([hidden])[data-kind=model]')) return;
    setText(message.text);
    input.focus();
  }
}

function editable(target) {
  return target instanceof HTMLElement && (target.isContentEditable || /^(INPUT|TEXTAREA|SELECT)$/.test(target.tagName));
}

// A key typed, or Return, while nothing editable has the focus goes to the composer.
document.addEventListener('keydown', event => {
  if (event.defaultPrevented || editable(event.target) || event.metaKey || event.ctrlKey || event.altKey) return;
  if (event.key === 'Enter') {
    event.preventDefault();
    input.focus();
  } else if (event.key.length === 1 && event.key !== ' ') input.focus();
});
// Space and a character typed with Option too: Space only focuses, as Return does; the character
// lands in the composer once it has the focus.
document.addEventListener('keydown', event => {
  if (event.defaultPrevented || editable(event.target) || event.ctrlKey || event.metaKey) return;
  if (event.key === ' ' && !event.altKey && !event.shiftKey) {
    event.preventDefault();
    input.focus();
  } else if (event.altKey && event.key.length === 1) input.focus();
});
// ⌘V goes to the menu, whose Paste reaches the page on whatever has the focus: outside anything editable, it lands in
// the composer, folded or attached as a paste there is.
document.addEventListener('paste', event => {
  if (event.defaultPrevented || editable(event.target)) return;
  input.focus();
  paste(event);
  if (event.defaultPrevented) return;
  event.preventDefault();
  const text = event.clipboardData && event.clipboardData.getData('text/plain');
  if (text) document.execCommand('insertText', false, text);
});
// The window coming back (Alt-Tab, a build swap) gives the composer the caret, unless something else has the focus
// or he left text selected.
addEventListener('focus', () => {
  const holder = document.activeElement;
  if ((!holder || holder === document.body || holder === document.documentElement) && document.getSelection().isCollapsed) input.focus({ preventScroll: true });
});
// A click on a blank spot focuses the composer; a click that selected text keeps its selection.
document.addEventListener('click', event => {
  const blank = [document.body, document.documentElement, $('transcript'), $('rows'), form, form.parentElement].includes(event.target);
  if (blank && document.getSelection().isCollapsed) input.focus();
});
form.addEventListener('submit', event => {
  event.preventDefault();
  if (!blocked()) submit();
});
for (const button of form.querySelectorAll('button')) button.addEventListener('mousedown', event => event.preventDefault());
$('stop').addEventListener('click', () => post({ type: 'stop' }));
// Escape with nothing open stops the turn. Whatever is open, its own Escape handler closes it
// and so changes the page: the observer, started before any handler runs, tells the two apart without a list of them.
const escapeWatch = new MutationObserver(() => {});
addEventListener('keydown', event => {
  if (!window.vcxKeys.is(event, 'stop')) return;
  escapeWatch.disconnect();
  escapeWatch.observe(document.documentElement, { attributes: true, childList: true, subtree: true });
}, true);
addEventListener('keydown', event => {
  if (!window.vcxKeys.is(event, 'stop')) return;
  const changed = escapeWatch.takeRecords().length > 0;
  escapeWatch.disconnect();
  if (!changed && !event.defaultPrevented && !event.isComposing && shared.meta.busy) post({ type: 'stop', source: 'Escape' });
});
input.addEventListener('keydown', keydown);
input.addEventListener('mousedown', () => {
  shared.pointing = true;
  shared.canRestoreSelection = false;
});
document.addEventListener('selectionchange', stepOverAttachments);
input.addEventListener('paste', paste);
input.addEventListener('input', () => {
  if (!applying) shared.history = null;
  // Typing again goes into the composer under the held copy: it gives way at once.
  if (!applying && flight?.held) { flight.held.remove(); flight.held = null; }
  // Text that is no command, typed over the command, goes under the draft it replaced.
  if (!applying && shared.savedDraft && input.value !== '' && !input.value.startsWith('/')) return void putBackDraft(input.value);
  if (!applying) edited();
});
input.addEventListener('scroll', () => { marks.scrollTop = input.scrollTop; }, { passive: true });
input.addEventListener('select', updatePalette);
input.addEventListener('click', updatePalette);
input.addEventListener('keyup', event => (event.key.startsWith('Arrow') || event.key === 'Home' || event.key === 'End') && !palette.kind && updatePalette());

window.composer = { receive, showCommands, restoreSelection, ride, FLIGHT_HOLD_MS, flushDraft };
input.focus();

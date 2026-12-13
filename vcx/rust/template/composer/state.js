// What the parts of the composer share: the draft being written, its attachments and the session.

export const RESUME_COMMAND = /^\/resume (.*)$/i;
// Until its row is drawn the copy holds the sent text where it was typed, for at most this long before it fades.
export const FLIGHT_HOLD_MS = 400;
// `/r <answer>` is a message, not a command: the next task shown in the chat, quoted, then his answer.
export const REPLY_COMMAND = /^\/r(?:\s+([\s\S]*))?$/i;
export const chips = new Map();
export const prompts = new Map();
export const palette = { kind: '', key: '', start: 0, end: 0, query: '', whole: false, options: [], selected: 0, home: 0, dismissed: '' };

// What more than one of these files writes.
export const shared = {
  meta: {},
  generation: 0,
  saveTimer: 0,
  history: null,
  canRestoreSelection: true,
  // The draft a status chip or a settings row wrote its command over, put back on Escape or
  // once the command ran.
  savedDraft: null,
  pointing: false,
};

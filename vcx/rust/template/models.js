// What each model is called and the colour it keeps: the status bar, the pickers and the debates all ask here.
(() => {
  'use strict';

  // The Swift `debateColor`: a speaker of a debate keeps its colour in every round, one without a line here is grey.
  const COLORS = { claude: '199, 97, 56', codex: '10, 122, 102', qwen: '51, 97, 209', agy: '133, 77, 199', gemini: '209, 64, 128' };
  // The words that name a model's maker: left out once another word names the model ("gpt-6.3-astra" is Astra 6.3).
  const MAKERS = ['claude', 'codex', 'gpt'];
  const ACRONYMS = ['gpt'];
  const NOT_CONNECTED = 'Not connected';

  const capitalized = word => ACRONYMS.includes(word.toLowerCase()) ? word.toUpperCase() : word.charAt(0).toUpperCase() + word.slice(1).toLowerCase();

  // "claude-opus-5-5" reads "Opus 5.5", "gpt-6.3-astra" "Astra 6.3"; a name already read stays as it is.
  function name(id) {
    const words = id.replace(/-(\d{1,2})-(\d{1,2})\b/, '-$1.$2').split(/[- ]+/).filter(Boolean);
    while (MAKERS.includes(words[0]?.toLowerCase()) && words.slice(1).some(word => /^[a-z]/i.test(word))) words.shift();
    const version = /^\d+(\.\d+)*$/.test(words[0]) && words.length > 1 ? [words.shift()] : [];
    return [...words, ...version].map(capitalized).join(' ');
  }

  // The session's own model, `missing` while there is none.
  function own(meta, missing = NOT_CONNECTED) {
    return !meta.modelLabel || meta.modelLabel === NOT_CONNECTED ? missing : name(meta.modelLabel);
  }

  // A turn whose script gave no model id ("qwen", "gemini web") goes by its speaker.
  function speaker(turn, meta) {
    if (turn.speaker === 'claude') return own(meta, 'Claude');
    return /\d/.test(turn.model) ? name(turn.model) : [capitalized(turn.speaker), turn.model].filter(Boolean).join(' ');
  }

  // The model a round still running asks, read from its script ("ask-qwen.sh").
  function asked(command) {
    return capitalized(/ask-([a-z]+)\.sh/.exec(command)?.[1] || 'codex');
  }

  window.vcxModels = { COLORS, name, own, speaker, asked };
})();

// What each model is called and the colour it keeps: the status bar, the pickers and the debates all ask here.
(() => {
  'use strict';

  // A speaker of a debate keeps its colour in every round, one without a line here is grey.
  const COLORS = { ...Object.fromEntries(window.vcxProviders.all.map(({ name, color }) => [name, color])), gemini: '209, 64, 128' };
  // The words that name a model's maker: left out once another word names the model ("gpt-6.3-astra" is Astra 6.3).
  const MAKERS = window.vcxProviders.all.flatMap(({ makers }) => makers);
  const ACRONYMS = ['gpt'];
  const NOT_CONNECTED = 'Not connected';
  // The model word the deep skill's website rounds carry (show-round.sh: "<site> web").
  const WEB = 'web';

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
    const host = window.vcxProviders.host();
    if (turn.speaker === host.name) return own(meta, host.label);
    if (/\d/.test(turn.model)) return name(turn.model);
    // A website's round ("qwenchat web") goes by its provider's name: "Qwen web".
    const label = turn.model === WEB ? window.vcxProviders.named(turn.speaker)?.label : '';
    return [label || capitalized(turn.speaker), turn.model].filter(Boolean).join(' ');
  }

  // The quota line a debate's turn counts against, among those that could be read; none for a local model. The lines
  // (vcx-app's quota.rs) start with a provider's label; a website's line, its provider's too, is called as the speaker,
  // but for case and spaces ("DeepSeek web" for the speaker "deepseek", "Qwen web" for "qwenchat").
  function quota(turn, meta, lines) {
    const agent = window.vcxProviders.named(turn.speaker)?.label, website = folded(speaker(turn, meta));
    return lines.find(line => /^\d/.test(line.week) && (agent && (line.agent === agent || line.agent.startsWith(`${agent} · `)) || folded(line.agent) === website));
  }

  const folded = text => text.toLowerCase().replace(/\s+/g, '');

  // The model a round still running asks, read from its script ("ask-qwen.sh").
  function asked(command) {
    return capitalized(/ask-([a-z]+)\.sh/.exec(command)?.[1] || window.vcxProviders.default().name);
  }

  window.vcxModels = { COLORS, name, own, speaker, quota, asked };
})();

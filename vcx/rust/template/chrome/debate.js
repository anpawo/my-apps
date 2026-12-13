// The models of a debate and their quotas.

import { post } from './parts.js';
import { usageHue } from './facts.js';
import { COLORS, COMPACT_TOKENS, NO_FIGURE, shown, state, WEEK_USED } from './state.js';

// Where a quota line's week names its reset, told by the pill's tooltip: `32% - reset Thu 18h00`.
const QUOTA_RESET = / - (reset .+)$/;
// A web line counts the day's prompts instead: `1/25 today - reset 00h00`.
const WEB_USED = /^(\d+)\/(\d+)/;

// The turns the other models took in this conversation's debates.
function debateTurns() {
  return state.order.map(id => state.rows.get(id)).filter(row => row && row.kind === 'debate')
    .flatMap(row => row.items.flatMap(item => item.turns || [])).filter(turn => turn.speaker !== window.vcxProviders.host().name);
}

// Each other model that spoke in this conversation's debates, by name, at its last turn.
export function debateModels() {
  const own = window.vcxModels.own(state.meta), models = new Map();
  for (const turn of debateTurns()) {
    const name = window.vcxModels.speaker(turn, state.meta);
    if (name !== own) models.set(name, turn);
  }
  return models;
}

// Another model's pills, as the session's own: its name and effort, its tokens, its week.
export function debateRow(name, turn) {
  const week = window.vcxModels.quota(turn, state.meta, state.quota || [])?.week || '';
  const percent = week.match(WEEK_USED), prompts = week.match(WEB_USED);
  const used = percent ? Number(percent[1]) : prompts && prompts[1] / prompts[2] * 100;
  const said = week.replace(QUOTA_RESET, '');
  return [
    { kind: `model:${name}`, text: name + (turn.effort ? ` - ${turn.effort}` : ''), color: debateColor(turn.speaker) },
    { kind: `tokens:${name}`, text: `${turn.tokens ? COMPACT_TOKENS.format(turn.tokens) : NO_FIGURE} tokens`, color: COLORS.tokens },
    { kind: `usage:${name}`, text: percent ? `${said} wk` : said || `${NO_FIGURE} wk`, title: week.match(QUOTA_RESET)?.[1], color: week ? usageHue(used) : COLORS.plain },
  ];
}

// The quota is read when a window shows a debate and at each new round, whose prompt it then counts.
export function askDebateQuota() {
  const rounds = debateTurns().length;
  if (rounds > shown.rounds) post({ type: 'quota' });
  shown.rounds = rounds;
}

function debateColor(speaker) {
  const color = window.vcxModels.COLORS[speaker];
  return color ? `rgb(${color})` : COLORS.plain;
}

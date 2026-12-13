// What the bar says of the session: model, folder, context, repository and usage.

import { COLORS, COMPACT_TOKENS } from './state.js';

const WEEKLY_RESET = /(% wk) - (reset .+?)(?= - |$)/;

export function effectiveEffort(meta) {
  return meta.effort || meta.defaultEffort || (meta.modelDefaultEfforts || {})[meta.model] || window.vcxProviders.of(meta)?.fallbackEffort || null;
}

// Until the provider reports its model, the effort read from settings may belong to another model.
export function modelLoading(meta) {
  return meta.ready === true && meta.model === meta.providerLabel;
}

export function modelStatus(meta) {
  if (modelLoading(meta)) return 'Loading…';
  const effort = effectiveEffort(meta);
  return window.vcxModels.own(meta) + (effort ? ` - ${effort}` : '');
}

// The repository's name, else the folder under ~/self as outer/last, else ~-relative.
export function directoryLabel(meta) {
  if (meta.repositoryDirectory) return meta.repositoryDirectory;
  const cwd = meta.cwd || '';
  const inSelf = cwd.match(/^\/Users\/[^/]+\/self\/(.+)$/);
  if (inSelf) {
    const parts = inSelf[1].split('/').filter(Boolean);
    return parts.length > 2 ? `${parts[0]}/${parts.at(-1)}` : parts.join('/');
  }
  const home = cwd.match(/^\/Users\/[^/]+(\/.*)?$/);
  return home ? `~${home[1] || ''}` : cwd;
}

export function contextChip(meta) {
  const used = COMPACT_TOKENS.format(meta.contextUsed || 0);
  return { kind: 'tokens', color: COLORS.tokens, text: `${used} tokens` };
}

export function repositoryLabel(meta) {
  return `@${meta.branch}${meta.repositoryStatus ? ` - ${meta.repositoryStatus}` : ''}`;
}

export function repositoryColor(meta) {
  return { uncommitted: COLORS.uncommitted, unpushed: COLORS.unpushed, 'up to date': COLORS.ready }[meta.repositoryStatus] || COLORS.plain;
}

export function showsUsage(meta) {
  return window.vcxProviders.of(meta)?.usage !== false && !!meta.usage;
}

export function usageChip(meta) {
  const usage = meta.usage;
  return { kind: 'usage', text: usage.replace(WEEKLY_RESET, '$1'), title: usage.match(WEEKLY_RESET)?.[2], color: usageColor(meta) };
}

// Green at no usage, through amber, to red at the whole plan.
function usageColor(meta) {
  return typeof meta.usagePercent === 'number' ? usageHue(meta.usagePercent) : COLORS.plain;
}

export function usageHue(percent) {
  const hue = (1 - Math.min(100, Math.max(0, percent)) / 100) / 3;
  return hsb(hue, 0.85, 0.45);
}

function hsb(hue, saturation, brightness) {
  const channel = n => {
    const k = (n + hue * 6) % 6;
    return Math.round(255 * (brightness - brightness * saturation * Math.max(0, Math.min(k, 4 - k, 1))));
  };
  return `rgb(${channel(5)} ${channel(3)} ${channel(1)})`;
}

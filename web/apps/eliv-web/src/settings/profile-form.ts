import type { SelectOption } from 'veil-ui';
import { EFFORT_CHOICES, type HarnessKind, type ProfileDetails, type ProfilePublic } from '$core';

export const HARNESS_OPTIONS: readonly SelectOption[] = [
  { value: 'claude', label: 'Claude Code' },
  { value: 'agy', label: 'Antigravity' },
  { value: 'pi', label: 'Pi' },
  { value: 'shell', label: 'Shell' },
];

export const EFFORT_SELECT_OPTIONS: readonly SelectOption[] = [
  { value: '', label: 'Harness default' },
  ...EFFORT_CHOICES.map((e) => ({ value: e.value, label: e.label })),
];

export const HARNESS_LABEL: Readonly<Record<HarnessKind, string>> = {
  claude: 'Claude Code',
  agy: 'Antigravity',
  pi: 'Pi',
  shell: 'Shell',
};

export const CONFIG_DIR_ENV_KEY: Readonly<Partial<Record<HarnessKind, string>>> = {
  claude: 'CLAUDE_CONFIG_DIR',
  agy: 'ANTIGRAVITY_APP_DATA_DIR',
  pi: 'PI_CODING_AGENT_DIR',
};

export const CONFIG_DIR_PLACEHOLDER: Readonly<Partial<Record<HarnessKind, string>>> = {
  claude: '~/.claude-alt',
  agy: '~/.gemini/antigravity-alt',
  pi: '~/.pi-alt',
};

export interface HarnessStarter {
  readonly label: string;
  readonly binary: string;
  readonly supportsDelegation: boolean;
  readonly allowDelegation: boolean;
  readonly delegateArgs: string;
}

export const PROFILE_STARTERS: Readonly<Record<HarnessKind, HarnessStarter>> = {
  claude: {
    label: 'Claude',
    binary: 'claude',
    supportsDelegation: true,
    allowDelegation: false,
    delegateArgs: '--permission-mode acceptEdits',
  },
  agy: { label: 'Antigravity', binary: 'agy', supportsDelegation: false, allowDelegation: false, delegateArgs: '' },
  pi: { label: 'Pi', binary: 'pi', supportsDelegation: true, allowDelegation: true, delegateArgs: '' },
  shell: { label: 'Shell', binary: 'pwsh', supportsDelegation: false, allowDelegation: false, delegateArgs: '' },
};

export function slugifyProfileId(raw: string): string {
  return raw
    .trim()
    .toLowerCase()
    .replaceAll(/[^a-z0-9_-]+/gu, '-')
    .replaceAll(/^-+|-+$/gu, '')
    .slice(0, 48);
}

export function cleanBadgeDraft(raw: string): string {
  return raw
    .replaceAll(/[^a-z0-9]/giu, '')
    .toUpperCase()
    .slice(0, 2);
}

export function parseArgsLine(raw: string): readonly string[] {
  const out: string[] = [];
  let current = '';
  let quote: '"' | "'" | null = null;
  for (const ch of raw) {
    if (quote !== null) {
      if (ch === quote) quote = null;
      else current += ch;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
    } else if (/\s/u.test(ch)) {
      if (current !== '') {
        out.push(current);
        current = '';
      }
    } else {
      current += ch;
    }
  }
  if (current !== '') out.push(current);
  return out;
}

export function formatArgsLine(args: readonly string[]): string {
  return args.map((a) => (/\s/u.test(a) ? `"${a}"` : a)).join(' ');
}

export function parseModelsLine(raw: string): readonly string[] {
  return raw
    .split(/[,\n]/u)
    .map((s) => s.trim())
    .filter((s) => s !== '');
}

export function parseEnvLines(raw: string): Readonly<Record<string, string>> {
  const out: Record<string, string> = {};
  for (const line of raw.split(/\r?\n/u)) {
    const trimmed = line.trim();
    if (trimmed === '' || trimmed.startsWith('#')) continue;
    const eq = trimmed.indexOf('=');
    if (eq <= 0) continue;
    const key = trimmed.slice(0, eq).trim();
    const val = trimmed.slice(eq + 1).trim();
    if (key !== '') out[key] = val;
  }
  return out;
}

export function formatEnvLines(env: Readonly<Record<string, string>>, excludeKey?: string): string {
  const lines: string[] = [];
  for (const [k, v] of Object.entries(env)) {
    if (k !== excludeKey) lines.push(`${k}=${v}`);
  }
  return lines.join('\n');
}

function normalizeDirKey(raw: string | undefined): string {
  return (raw ?? '').trim().replaceAll('\\', '/').replace(/\/+$/u, '').toLowerCase();
}

/** Returns labels of other profiles of the same harness sharing the same config directory (or both using default). */
export function findConfigDirConflicts(
  profiles: readonly ProfilePublic[],
  editingName: string | null,
  harness: HarnessKind,
  configDirDraft: string,
): readonly string[] {
  if (harness === 'shell') return [];
  const target = normalizeDirKey(configDirDraft);
  return profiles
    .filter((p) => p.harness === harness && p.name !== editingName && normalizeDirKey(p.config_dir) === target)
    .map((p) => p.label);
}

export function toPublicFromDetails(d: ProfileDetails): ProfilePublic {
  return {
    name: d.name,
    harness: d.harness,
    label: d.label,
    binary: d.binary,
    ...(d.badge === undefined ? {} : { badge: d.badge }),
    available: d.available,
    is_batch_shim: d.is_batch_shim,
    hook_mode: d.hook_mode,
    supports_import: d.harness !== 'shell',
    supports_delegation: d.supports_delegation,
    allow_delegation: d.effective_allow_delegation,
    model: d.model,
    models: d.models,
    effort: d.effort,
    ...(d.config_dir === undefined ? {} : { config_dir: d.config_dir }),
    ...(d.effective_cache_warning === undefined ? {} : { cache_warning: d.effective_cache_warning }),
    source: d.source,
  };
}

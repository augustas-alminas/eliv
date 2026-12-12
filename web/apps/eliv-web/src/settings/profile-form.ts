import type { SelectOption } from 'veil-ui';
import { EFFORT_CHOICES, type HarnessKind, type ProfileDetails, type ProfilePublic } from '$core';

export const HARNESS_OPTIONS: readonly SelectOption[] = [
  { value: 'claude', label: 'Claude Code' },
  { value: 'codex', label: 'Codex' },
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
  codex: 'Codex',
  agy: 'Antigravity',
  pi: 'Pi',
  shell: 'Shell',
};

export const CONFIG_DIR_ENV_KEY: Readonly<Partial<Record<HarnessKind, string>>> = {
  claude: 'CLAUDE_CONFIG_DIR',
  codex: 'CODEX_HOME',
  agy: 'ANTIGRAVITY_APP_DATA_DIR',
  pi: 'PI_CODING_AGENT_DIR',
};

export const CONFIG_DIR_PLACEHOLDER: Readonly<Partial<Record<HarnessKind, string>>> = {
  claude: '~/.claude-api',
  codex: '~/.codex-custom',
  agy: '~/.gemini/antigravity-custom',
  pi: '~/.pi-custom',
};

export interface HarnessStarter {
  readonly label: string;
  readonly binary: string;
  readonly supportsDelegation: boolean;
  readonly allowDelegation: boolean;
  readonly delegateArgs: readonly string[];
}

export const PROFILE_STARTERS: Readonly<Record<HarnessKind, HarnessStarter>> = {
  claude: {
    label: 'Claude',
    binary: 'claude',
    supportsDelegation: true,
    allowDelegation: false,
    delegateArgs: ['--permission-mode', 'acceptEdits'],
  },
  codex: { label: 'Codex', binary: 'codex', supportsDelegation: true, allowDelegation: false, delegateArgs: [] },
  agy: { label: 'Antigravity', binary: 'agy', supportsDelegation: false, allowDelegation: false, delegateArgs: [] },
  pi: { label: 'Pi', binary: 'pi', supportsDelegation: true, allowDelegation: true, delegateArgs: [] },
  shell: { label: 'Shell', binary: 'pwsh', supportsDelegation: false, allowDelegation: false, delegateArgs: [] },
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

export function parseModelsLine(raw: string): readonly string[] {
  return raw
    .split(/[,\n]/u)
    .map((s) => s.trim())
    .filter((s) => s !== '');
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
    ...(d.resolved_path === undefined ? {} : { resolved_path: d.resolved_path }),
    ...(d.version === undefined ? {} : { version: d.version }),
    supports_update: d.supports_update ?? d.harness !== 'shell',
    is_batch_shim: d.is_batch_shim,
    hook_mode: d.hook_mode,
    supports_import: d.harness !== 'shell',
    supports_delegation: d.supports_delegation,
    allow_delegation: d.effective_allow_delegation,
    model: d.model,
    models: d.models,
    effort: d.effort,
    ...(d.config_dir === undefined ? {} : { config_dir: d.config_dir }),
    ...(d.cache_warning === undefined ? {} : { cache_warning: d.cache_warning }),
  };
}

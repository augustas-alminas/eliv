import type { ProfilePublic } from './profile-types';
import type { LaunchHarness, ProjectLaunchArgs } from './types';

export const LAUNCH_HARNESSES: readonly LaunchHarness[] = ['claude', 'codex', 'agy', 'pi'];
export const MAX_LAUNCH_ARGS = 32;
export const MAX_ENV_VARS = 64;

export interface ArgGroup {
  readonly index: number;
  readonly flag: string | null;
  readonly value: string | null;
  readonly joined: boolean;
  readonly tokens: readonly string[];
}

export interface EnvEntry {
  readonly key: string;
  readonly value: string;
}

export interface EnvValidationOptions {
  readonly editingKey?: string;
  readonly forbidReserved?: boolean;
  readonly excludeKey?: string;
}

export interface LaunchShimConflict {
  readonly profile: string;
  readonly char: string;
}

/** Splits a command-line string into tokens; `'…'` and `"…"` keep spaces inside a single token. */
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

/** Formats one argument token, quoting it when empty or containing whitespace. */
export function formatArgToken(arg: string): string {
  return arg === '' || /\s/u.test(arg) ? `"${arg}"` : arg;
}

export function formatArgsLine(args: readonly string[]): string {
  return args.map((a) => formatArgToken(a)).join(' ');
}

/** Appends a picked folder path onto an argument draft, preserving `--flag=` or separating with a space. */
export function appendFolderToken(draft: string, folder: string): string {
  const token = formatArgToken(folder);
  const trimmedEnd = draft.trimEnd();
  if (trimmedEnd === '') return token;
  if (trimmedEnd.endsWith('=')) return `${trimmedEnd}${token}`;
  return `${trimmedEnd} ${token}`;
}

function isStandaloneFlag(token: string): boolean {
  return token.startsWith('-') && token.length > 1 && token !== '--' && !token.includes('=');
}

function splitJoinedFlag(token: string): { readonly flag: string; readonly value: string } | null {
  if (!token.startsWith('-') || token.length <= 2) return null;
  const eq = token.indexOf('=');
  if (eq <= 1) return null;
  return { flag: token.slice(0, eq), value: token.slice(eq + 1) };
}

/** Groups adjacent `--flag value` pairs for readable rows while keeping lossless round-trip tokens. */
export function groupArgTokens(args: readonly string[]): readonly ArgGroup[] {
  const groups: ArgGroup[] = [];
  let i = 0;
  while (i < args.length) {
    const token = args[i] ?? '';
    const next = args[i + 1];
    const joined = splitJoinedFlag(token);
    if (isStandaloneFlag(token) && next !== undefined && !next.startsWith('-')) {
      groups.push({ index: groups.length, flag: token, value: next, joined: false, tokens: [token, next] });
      i += 2;
    } else if (joined !== null) {
      groups.push({ index: groups.length, flag: joined.flag, value: joined.value, joined: true, tokens: [token] });
      i += 1;
    } else if (token.startsWith('-')) {
      groups.push({ index: groups.length, flag: token, value: null, joined: false, tokens: [token] });
      i += 1;
    } else {
      groups.push({ index: groups.length, flag: null, value: token, joined: false, tokens: [token] });
      i += 1;
    }
  }
  return groups;
}

export function flattenArgGroups(groups: readonly ArgGroup[]): readonly string[] {
  return groups.flatMap((g) => g.tokens);
}

export function moveArgGroup(groups: readonly ArgGroup[], index: number, delta: -1 | 1): readonly string[] {
  const target = index + delta;
  if (index < 0 || target < 0 || index >= groups.length || target >= groups.length) {
    return flattenArgGroups(groups);
  }
  const copy = [...groups];
  const item = copy[index];
  const other = copy[target];
  if (item === undefined || other === undefined) return flattenArgGroups(groups);
  copy[index] = other;
  copy[target] = item;
  return flattenArgGroups(copy);
}

export function replaceArgGroup(groups: readonly ArgGroup[], index: number, raw: string): readonly string[] {
  const parsed = parseArgsLine(raw);
  return groups.flatMap((group, i) => (i === index ? parsed : group.tokens));
}

export function removeArgGroup(groups: readonly ArgGroup[], index: number): readonly string[] {
  return groups.flatMap((group, i) => (i === index ? [] : group.tokens));
}

export function appendArgsLine(args: readonly string[], raw: string): readonly string[] {
  const added = parseArgsLine(raw);
  return added.length === 0 ? args : [...args, ...added];
}

export function sameArgs(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((arg, i) => arg === b[i]);
}

/** Replaces one harness's project launch args; empty lists omit the harness key. */
export function withLaunchArgs(
  args: ProjectLaunchArgs,
  harness: LaunchHarness,
  list: readonly string[],
): ProjectLaunchArgs {
  const next: Partial<Record<LaunchHarness, readonly string[]>> = {};
  for (const h of LAUNCH_HARNESSES) {
    const value = h === harness ? list : args[h];
    if (value !== undefined && value.length > 0) next[h] = value;
  }
  return next;
}

/** Chooses the most helpful default harness tab for a project's Launch card. */
export function initialLaunchHarness(
  profiles: readonly ProfilePublic[],
  args: ProjectLaunchArgs,
  defaultProfileName: string | null,
): LaunchHarness {
  if (defaultProfileName !== null) {
    const def = profiles.find((p) => p.name === defaultProfileName);
    if (def !== undefined && def.harness !== 'shell') return def.harness;
  }
  const withArgs = LAUNCH_HARNESSES.find((h) => (args[h]?.length ?? 0) > 0);
  if (withArgs !== undefined) return withArgs;
  const withProfile = LAUNCH_HARNESSES.find((h) => profiles.some((p) => p.harness === h));
  return withProfile ?? 'claude';
}

const SHIM_UNSAFE = /[\p{Cc}"%!^&|<>()]/u;

/** First character `cmd.exe` could interpret when passing args to a `.cmd`/`.bat` shim, or `null`. */
export function shimUnsafeChar(arg: string): string | null {
  return SHIM_UNSAFE.exec(arg)?.[0] ?? null;
}

export function firstShimUnsafeChar(args: readonly string[]): string | null {
  for (const arg of args) {
    const bad = shimUnsafeChar(arg);
    if (bad !== null) return bad;
  }
  return null;
}

/** Returns a batch-shim conflict for a harness if any profile of that harness uses a `.cmd`/`.bat` shim. */
export function launchShimConflict(
  profiles: readonly ProfilePublic[],
  harness: LaunchHarness,
  args: readonly string[],
): LaunchShimConflict | null {
  const char = firstShimUnsafeChar(args);
  if (char === null) return null;
  const shim = profiles.find((p) => p.harness === harness && p.is_batch_shim === true);
  return shim === undefined ? null : { profile: shim.label, char };
}

export function isReservedEnvKey(key: string): boolean {
  return /^eliv_/iu.test(key.trim());
}

/** Converts an env map to alphabetically sorted entries, optionally hiding a dedicated field key. */
export function envEntriesOf(env: Readonly<Record<string, string>>, excludeKey?: string): readonly EnvEntry[] {
  const hidden = excludeKey?.toLowerCase();
  return Object.keys(env)
    .filter((key) => hidden === undefined || key.toLowerCase() !== hidden)
    .toSorted((a, b) => a.localeCompare(b))
    .map((key) => ({ key, value: env[key] ?? '' }));
}

export function parseEnvPaste(raw: string): EnvEntry | null {
  const trimmed = raw.trim();
  const eq = trimmed.indexOf('=');
  if (eq <= 0) return null;
  const key = trimmed.slice(0, eq).trim();
  if (key === '' || /\s/u.test(key)) return null;
  return { key, value: trimmed.slice(eq + 1).trim() };
}

export function validateEnvEntry(
  entries: readonly EnvEntry[],
  rawKey: string,
  opts: EnvValidationOptions = {},
): string | null {
  const key = rawKey.trim();
  if (key === '') return 'Variable name is required.';
  if (/[\s\p{Cc}=]/u.test(key)) return 'Variable names cannot contain spaces or =.';
  if (opts.forbidReserved !== false && isReservedEnvKey(key)) return 'ELIV_* variables are set by ELIV itself.';
  if (opts.excludeKey !== undefined && key.toLowerCase() === opts.excludeKey.toLowerCase()) {
    return `Use the Config directory field above for ${opts.excludeKey}.`;
  }
  const lower = key.toLowerCase();
  const editingLower = opts.editingKey?.toLowerCase();
  const dup = entries.find((e) => e.key.toLowerCase() === lower && e.key.toLowerCase() !== editingLower);
  if (dup !== undefined) return `${dup.key} is already set.`;
  if (opts.editingKey === undefined && entries.length >= MAX_ENV_VARS) {
    return `At most ${String(MAX_ENV_VARS)} environment variables.`;
  }
  return null;
}

export function upsertEnvEntry(
  env: Readonly<Record<string, string>>,
  rawKey: string,
  rawValue: string,
  replaceKey?: string,
): Readonly<Record<string, string>> {
  const key = rawKey.trim();
  const value = rawValue.trim();
  const next: Record<string, string> = {};
  for (const [k, v] of Object.entries(env)) {
    if (replaceKey !== undefined && k === replaceKey) continue;
    next[k] = v;
  }
  if (key !== '') next[key] = value;
  return next;
}

export function removeEnvEntry(env: Readonly<Record<string, string>>, key: string): Readonly<Record<string, string>> {
  const next: Record<string, string> = {};
  for (const [k, v] of Object.entries(env)) {
    if (k !== key) next[k] = v;
  }
  return next;
}

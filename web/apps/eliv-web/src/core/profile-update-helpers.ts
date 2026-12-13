import type { HarnessKind, ProfilePublic, ProfileUpdateView, ProfileVersionUpdate, SessionView } from './types';

export interface UpdatableBinaryGroup {
  readonly key: string;
  readonly binaryPath: string;
  readonly harness: HarnessKind;
  readonly primaryProfile: ProfilePublic;
  readonly profiles: readonly ProfilePublic[];
  readonly version: string | undefined;
}

export function normalizeBinaryKey(path: string | undefined): string {
  if (path === undefined) return '';
  return path.trim().replaceAll('\\', '/').replace(/\/+$/u, '').toLowerCase();
}

export function harnessDisplayName(harness: HarnessKind, fallbackLabel: string): string {
  if (harness === 'claude') return 'Claude Code';
  if (harness === 'codex') return 'Codex';
  if (harness === 'agy') return 'Antigravity';
  if (harness === 'pi') return 'Pi';
  return fallbackLabel;
}

export function applyProfileVersionUpdates(
  profiles: readonly ProfilePublic[],
  updates: readonly ProfileVersionUpdate[],
): readonly ProfilePublic[] {
  if (updates.length === 0) return profiles;
  const byName = new Map(updates.map((u) => [u.name, u]));
  let changed = false;
  const next = profiles.map((p) => {
    const patch = byName.get(p.name);
    if (patch === undefined) return p;
    const nextVer = patch.version;
    const nextResolved = patch.resolved_path ?? p.resolved_path;
    if (p.version === nextVer && p.resolved_path === nextResolved) return p;
    changed = true;
    const out: ProfilePublic = {
      ...p,
      ...(nextResolved === undefined ? {} : { resolved_path: nextResolved }),
      ...(nextVer === undefined ? {} : { version: nextVer }),
    };
    if (nextVer === undefined && 'version' in out) {
      const { version: _drop, ...rest } = out;
      return rest;
    }
    return out;
  });
  return changed ? next : profiles;
}

export function profileUpdateStatus(current: ProfileUpdateView): {
  readonly tone: 'info' | 'ok' | 'fail' | 'neutral' | 'warn';
  readonly label: string;
} {
  if (current.state === 'running') return { tone: 'info', label: 'Updating' };
  if (current.state === 'failed') return { tone: 'fail', label: 'Failed' };
  if (current.state === 'cancelled') return { tone: 'neutral', label: 'Cancelled' };
  if (current.warning !== undefined) return { tone: 'warn', label: 'Finished with warnings' };
  if (current.version_before !== undefined && current.version_after !== undefined) {
    return current.version_before === current.version_after
      ? { tone: 'ok', label: 'Up to date' }
      : { tone: 'ok', label: 'Updated' };
  }
  return { tone: 'ok', label: 'Finished' };
}

function mergeProfileUpdate(prev: ProfileUpdateView, incoming: ProfileUpdateView): ProfileUpdateView {
  // Never let a late HTTP `running` response regress a terminal state already received via WebSocket.
  if (prev.state !== 'running' && incoming.state === 'running') return prev;
  return {
    ...incoming,
    ...(incoming.warning === undefined && prev.warning !== undefined ? { warning: prev.warning } : {}),
    ...(incoming.version_before === undefined && prev.version_before !== undefined
      ? { version_before: prev.version_before }
      : {}),
    ...(incoming.version_after === undefined && prev.version_after !== undefined
      ? { version_after: prev.version_after }
      : {}),
    ...(incoming.exit_code === undefined && prev.exit_code !== undefined ? { exit_code: prev.exit_code } : {}),
    ...(incoming.finished_at === undefined && prev.finished_at !== undefined ? { finished_at: prev.finished_at } : {}),
  };
}

export function upsertProfileUpdate(
  list: readonly ProfileUpdateView[],
  update: ProfileUpdateView,
): readonly ProfileUpdateView[] {
  const idx = list.findIndex((r) => r.run_id === update.run_id);
  const next = idx === -1 ? [update, ...list] : list.map((r, i) => (i === idx ? mergeProfileUpdate(r, update) : r));
  return next.toSorted((a, b) => b.started_at - a.started_at);
}

export function findRunningUpdateForProfile(
  updates: readonly ProfileUpdateView[],
  profile: ProfilePublic,
): ProfileUpdateView | undefined {
  const targetKey = normalizeBinaryKey(profile.resolved_path);
  return updates.find((run) => {
    if (run.state !== 'running') return false;
    if (run.profile_name === profile.name || run.shared_profiles.includes(profile.name)) return true;
    return targetKey !== '' && normalizeBinaryKey(run.binary_path) === targetKey;
  });
}

export function profilesSharingBinary(
  profiles: readonly ProfilePublic[],
  target: ProfilePublic,
): readonly ProfilePublic[] {
  const key = normalizeBinaryKey(target.resolved_path);
  if (key === '') return [target];
  return profiles.filter((p) => normalizeBinaryKey(p.resolved_path) === key);
}

export function liveSessionsUsingBinary(
  liveSessions: readonly SessionView[],
  profiles: readonly ProfilePublic[],
  binaryPath: string,
  sharedProfileNames: readonly string[],
): readonly SessionView[] {
  const targetKey = normalizeBinaryKey(binaryPath);
  const matchingNames = new Set(sharedProfileNames);
  if (targetKey !== '') {
    for (const p of profiles) {
      if (normalizeBinaryKey(p.resolved_path) === targetKey) matchingNames.add(p.name);
    }
  }
  return liveSessions.filter((s) => s.pty_alive && matchingNames.has(s.profile_name));
}

export function deduplicatedUpdatableBinaries(profiles: readonly ProfilePublic[]): readonly UpdatableBinaryGroup[] {
  const groups = new Map<string, ProfilePublic[]>();
  for (const p of profiles) {
    if (!p.available || p.supports_update === false || p.harness === 'shell') continue;
    const key = normalizeBinaryKey(p.resolved_path) || `${p.harness}:${p.binary.toLowerCase()}`;
    const list = groups.get(key);
    if (list === undefined) {
      groups.set(key, [p]);
    } else {
      list.push(p);
    }
  }
  const out: UpdatableBinaryGroup[] = [];
  for (const [key, list] of groups) {
    const primary = list[0];
    if (primary === undefined) continue;
    const version = list.find((p) => p.version !== undefined)?.version;
    out.push({
      key,
      binaryPath: primary.resolved_path ?? primary.binary,
      harness: primary.harness,
      primaryProfile: primary,
      profiles: list,
      version,
    });
  }
  return out;
}

export function formatUpdateDuration(startedAt: number, finishedAt: number | undefined, nowMs: number): string {
  const end = finishedAt ?? nowMs;
  const secs = Math.max(0, (end - startedAt) / 1000);
  if (secs < 60) return `${secs.toFixed(1)}s`;
  const mins = Math.floor(secs / 60);
  const rem = Math.floor(secs % 60);
  return `${String(mins)}m ${String(rem)}s`;
}

/* oxlint-disable typescript/prefer-readonly-parameter-types -- ReadonlyMap parameters are only read or copied */
import { sendDesktopNotification } from './desktop';
import type { CacheWarningRule, HarnessKind, ProfilePublic, SessionView } from './types';

const RULES_STORAGE_KEY = 'eliv.cacheWarnings';
const DISMISSED_STORAGE_KEY = 'eliv.cacheWarningsDismissed';
const MS_PER_MIN = 60_000;
const VALID_HARNESSES: readonly HarnessKind[] = ['claude', 'agy', 'pi'];

export type HarnessCacheRules = Readonly<Partial<Record<HarnessKind, CacheWarningRule>>>;

export interface ExpiringSession {
  readonly session: SessionView;
  readonly remainingMs: number;
  readonly remainingMins: number;
  readonly notify: boolean;
}

function isRecord(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null;
}

function parseRule(raw: unknown): CacheWarningRule | null {
  if (!isRecord(raw)) return null;
  const warn = typeof raw['warn_after_mins'] === 'number' ? Math.floor(raw['warn_after_mins']) : 0;
  const expire = typeof raw['expire_after_mins'] === 'number' ? Math.floor(raw['expire_after_mins']) : 0;
  const notify = raw['notify'] !== false;
  if (!Number.isFinite(warn) || !Number.isFinite(expire) || warn < 0 || expire < 0) return null;
  return { warn_after_mins: warn, expire_after_mins: expire, notify };
}

function readStoredRules(): HarnessCacheRules {
  try {
    const raw = globalThis.localStorage.getItem(RULES_STORAGE_KEY);
    if (raw === null) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed)) return {};
    const out: Partial<Record<HarnessKind, CacheWarningRule>> = {};
    for (const harness of VALID_HARNESSES) {
      const rule = parseRule(parsed[harness]);
      if (rule !== null) out[harness] = rule;
    }
    return out;
  } catch {
    return {};
  }
}

function writeStoredRules(rules: HarnessCacheRules): void {
  try {
    globalThis.localStorage.setItem(RULES_STORAGE_KEY, JSON.stringify(rules));
  } catch {
    // Ignore storage errors.
  }
}

function readDismissed(): ReadonlyMap<string, number> {
  try {
    const raw = globalThis.sessionStorage.getItem(DISMISSED_STORAGE_KEY);
    if (raw === null) return new Map();
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed)) return new Map();
    const map = new Map<string, number>();
    for (const [id, ts] of Object.entries(parsed)) {
      if (typeof ts === 'number' && Number.isFinite(ts)) map.set(id, ts);
    }
    return map;
  } catch {
    return new Map();
  }
}

function writeDismissed(map: ReadonlyMap<string, number>): void {
  try {
    globalThis.sessionStorage.setItem(DISMISSED_STORAGE_KEY, JSON.stringify(Object.fromEntries(map)));
  } catch {
    // Ignore storage errors.
  }
}

/** Resolves the active cache warning rule for a profile: `config.toml` wins over UI settings. */
export function resolveCacheWarningRule(
  profile: ProfilePublic | undefined,
  uiRules: HarnessCacheRules,
): CacheWarningRule | null {
  if (profile === undefined || profile.harness === 'shell') return null;
  const candidate = profile.cache_warning ?? uiRules[profile.harness];
  if (candidate === undefined) return null;
  if (candidate.warn_after_mins <= 0 || candidate.expire_after_mins <= candidate.warn_after_mins) return null;
  return candidate;
}

/** Formats remaining prompt-cache time into a crisp compact label (e.g. `~9m left`, `<1m left`). */
export function formatCacheRemaining(remainingMs: number): string {
  const mins = Math.ceil(remainingMs / MS_PER_MIN);
  if (mins <= 1) return '<1m left';
  return `~${String(mins)}m left`;
}

/**
 * Selects unsettled idle root sessions sitting inside `[warn_after_mins, expire_after_mins)` since `last_activity_at`
 * and not dismissed for the current idle cycle, ordered soonest-to-expire first. A stopped terminal counts too: the
 * prompt cache lives with the provider and stays warm across a stopped terminal or an ELIV restart, so resuming in
 * time still hits it. A session left at a compaction is skipped: what remains of its context is small, so a cold
 * cache costs little, and compacting is how a session gets set aside.
 */
export function evaluateExpiringSessions(
  sessions: readonly SessionView[],
  profilesByName: ReadonlyMap<string, ProfilePublic>,
  uiRules: HarnessCacheRules,
  dismissed: ReadonlyMap<string, number>,
  nowMs: number,
): readonly ExpiringSession[] {
  const out: ExpiringSession[] = [];
  for (const session of sessions) {
    if (session.status !== 'idle' || session.parent_session_id !== null) continue;
    if (session.compacted_at !== undefined) continue;
    const rule = resolveCacheWarningRule(profilesByName.get(session.profile_name), uiRules);
    if (rule === null) continue;
    if (dismissed.get(session.id) === session.last_activity_at) continue;
    const idleMs = nowMs - session.last_activity_at;
    const warnMs = rule.warn_after_mins * MS_PER_MIN;
    const expireMs = rule.expire_after_mins * MS_PER_MIN;
    if (idleMs < warnMs || idleMs >= expireMs) continue;
    const remainingMs = Math.max(0, expireMs - idleMs);
    out.push({
      session,
      remainingMs,
      remainingMins: Math.max(1, Math.ceil(remainingMs / MS_PER_MIN)),
      notify: rule.notify,
    });
  }
  return out.toSorted((a, b) => a.remainingMs - b.remainingMs);
}

export class CacheWarningStore {
  uiRules = $state<HarnessCacheRules>(readStoredRules());
  dismissed = $state<ReadonlyMap<string, number>>(readDismissed());
  readonly #notified = new Map<string, number>();

  setHarnessRule(harness: HarnessKind, rule: CacheWarningRule | null): void {
    const next: Partial<Record<HarnessKind, CacheWarningRule>> = { ...this.uiRules };
    if (rule === null || rule.warn_after_mins <= 0) {
      delete next[harness];
    } else {
      const expire = Math.max(rule.warn_after_mins + 1, rule.expire_after_mins);
      next[harness] = { warn_after_mins: rule.warn_after_mins, expire_after_mins: expire, notify: rule.notify };
    }
    this.uiRules = next;
    writeStoredRules(next);
  }

  dismiss(sessionId: string, lastActivityAt: number): void {
    const next = new Map([...this.dismissed, [sessionId, lastActivityAt]]);
    this.dismissed = next;
    writeDismissed(next);
  }

  evaluate(
    rootSessions: readonly SessionView[],
    profiles: readonly ProfilePublic[],
    nowMs: number,
  ): readonly ExpiringSession[] {
    const byName = new Map(profiles.map((p) => [p.name, p]));
    return evaluateExpiringSessions(rootSessions, byName, this.uiRules, this.dismissed, nowMs);
  }

  /** Fires at most one OS desktop notification per `(session.id, last_activity_at)` cycle. */
  notifyNewExpiring(
    expiring: readonly ExpiringSession[],
    projectNameFor: (projectId: string) => string | undefined,
    onSelect: (sessionId: string) => void,
  ): void {
    for (const item of expiring) {
      if (!item.notify) continue;
      const { session } = item;
      if (this.#notified.get(session.id) === session.last_activity_at) continue;
      this.#notified.set(session.id, session.last_activity_at);
      const proj = projectNameFor(session.project_id) ?? session.project_id;
      const title = `Cache expiring (${formatCacheRemaining(item.remainingMs)})`;
      const body = `${session.title} — ${proj}`;
      void sendDesktopNotification(title, body, () => {
        onSelect(session.id);
      });
    }
  }
}

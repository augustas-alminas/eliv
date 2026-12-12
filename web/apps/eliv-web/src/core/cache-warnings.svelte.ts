/* oxlint-disable typescript/prefer-readonly-parameter-types -- ReadonlyMap parameters are only read or copied */
import { sendDesktopNotification } from './desktop';
import type { PreferencesView } from './preferences-types';
import type { CacheWarningRule, HarnessKind, ProfilePublic, SessionView } from './types';

const MS_PER_MIN = 60_000;
const VALID_HARNESSES: readonly HarnessKind[] = ['claude', 'codex', 'agy', 'pi'];

export type HarnessCacheRules = Readonly<Partial<Record<HarnessKind, CacheWarningRule>>>;

export interface ExpiringSession {
  readonly session: SessionView;
  readonly remainingMs: number;
  readonly remainingMins: number;
  readonly notify: boolean;
}

/** Resolves the active cache warning rule for a profile: per-profile override wins over harness defaults. */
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
 * and not dismissed for the current idle cycle, ordered soonest-to-expire first.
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
    if (session.cache_warning_dismissed_at === session.last_activity_at) continue;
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

interface CacheWarningPersistence {
  readonly saveRule: (harness: HarnessKind, rule: CacheWarningRule | null) => Promise<void>;
  readonly dismissSession: (sessionId: string) => Promise<void>;
}

/** Rust-backed cache warning rules and server-synced dismissals (zero browser storage). */
export class CacheWarningStore {
  uiRules = $state.raw<HarnessCacheRules>({});
  dismissed = $state.raw<ReadonlyMap<string, number>>(new Map());
  readonly #notified = new Map<string, number>();
  #persist: CacheWarningPersistence | null = null;

  bindPersist(persist: CacheWarningPersistence): void {
    this.#persist = persist;
  }

  hydrate(prefs: PreferencesView): void {
    const out: Partial<Record<HarnessKind, CacheWarningRule>> = {};
    for (const harness of VALID_HARNESSES) {
      const rule = prefs.cache_warnings[harness];
      if (rule !== undefined) out[harness] = rule;
    }
    this.uiRules = out;
  }

  setHarnessRule(harness: HarnessKind, rule: CacheWarningRule | null): void {
    const next: Partial<Record<HarnessKind, CacheWarningRule>> = { ...this.uiRules };
    let normalized: CacheWarningRule | null = null;
    if (rule === null || rule.warn_after_mins <= 0) {
      delete next[harness];
    } else {
      const expire = Math.max(rule.warn_after_mins + 1, rule.expire_after_mins);
      normalized = { warn_after_mins: rule.warn_after_mins, expire_after_mins: expire, notify: rule.notify };
      next[harness] = normalized;
    }
    this.uiRules = next;
    void this.#persist?.saveRule(harness, normalized);
  }

  dismiss(sessionId: string, lastActivityAt: number): void {
    this.dismissed = new Map([...this.dismissed, [sessionId, lastActivityAt]]);
    void this.#persist?.dismissSession(sessionId);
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

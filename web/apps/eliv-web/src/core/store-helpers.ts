import type {
  ProfilePublic,
  ProjectBadgeTone,
  ProjectGroup,
  ProjectProviderStatus,
  ProjectRecord,
  SessionFileRecord,
  SessionView,
} from './types';
import { sessionWorkLabel } from './status';

export function normalizePathKey(path: string): string {
  return path.replaceAll('\\', '/').toLowerCase();
}

export function upsertSessionFile(
  list: readonly SessionFileRecord[],
  file: SessionFileRecord,
): readonly SessionFileRecord[] {
  const key = normalizePathKey(file.path);
  return [file, ...list.filter((item) => normalizePathKey(item.path) !== key)];
}

export function countStaleHooks(hooks: Readonly<Record<string, readonly ProjectProviderStatus[]>>): number {
  let sum = 0;
  for (const list of Object.values(hooks)) {
    for (const provider of list) {
      if (provider.stale) sum += 1;
    }
  }
  return sum;
}

/** The first project with a hook that needs a sync, so Settings can open on it. */
export function firstStaleProjectId(hooks: Readonly<Record<string, readonly ProjectProviderStatus[]>>): string | null {
  for (const [id, list] of Object.entries(hooks)) {
    if (list.some((provider) => provider.stale)) return id;
  }
  return null;
}

export interface ProjectSessionCount {
  readonly total: number;
  readonly live: number;
  /** The latest `last_activity_at` among the project's sessions. */
  readonly lastActivity: number;
}

/** Root sessions per project, how many have a live terminal, and when one was last active. */
export function projectSessionCounts(rootSessions: readonly SessionView[]): ReadonlyMap<string, ProjectSessionCount> {
  const map = new Map<string, ProjectSessionCount>();
  for (const s of rootSessions) {
    const cur = map.get(s.project_id) ?? { total: 0, live: 0, lastActivity: 0 };
    map.set(s.project_id, {
      total: cur.total + 1,
      live: cur.live + (s.pty_alive ? 1 : 0),
      lastActivity: Math.max(cur.lastActivity, s.last_activity_at),
    });
  }
  return map;
}

/** Projects with the most recently active first; projects without sessions keep their order after them. */
export function projectsByRecentActivity(
  projects: readonly ProjectRecord[],
  // oxlint-disable-next-line prefer-readonly-parameter-types -- the map is only read
  counts: ReadonlyMap<string, ProjectSessionCount>,
): readonly ProjectRecord[] {
  const last = (p: ProjectRecord): number => counts.get(p.id)?.lastActivity ?? 0;
  return projects.toSorted((a, b) => last(b) - last(a));
}

/** `1 live · 3 sessions`, as the Overview and the Projects screen word it. */
export function sessionCountLabel(count: ProjectSessionCount | undefined): string {
  if (count === undefined || count.total === 0) return 'No sessions';
  const sessions = `${String(count.total)} ${count.total === 1 ? 'session' : 'sessions'}`;
  return count.live > 0 ? `${String(count.live)} live · ${sessions}` : sessions;
}

/** The list with one item moved by `delta` places; unchanged when that would leave the list. */
export function moveItem<T>(list: readonly T[], index: number, delta: number): readonly T[] {
  const target = index + delta;
  const item = list[index];
  if (item === undefined || target < 0 || target >= list.length) return list;
  const rest = list.filter((_, i) => i !== index);
  return [...rest.slice(0, target), item, ...rest.slice(target)];
}

// oxlint-disable-next-line prefer-readonly-parameter-types -- the set is only copied
export function toggleInSet(set: ReadonlySet<string>, key: string): ReadonlySet<string> {
  const next = new Set(set);
  if (next.has(key)) next.delete(key);
  else next.add(key);
  return next;
}

export function selectWaitingSessions(sessions: readonly SessionView[]): readonly SessionView[] {
  return sessions
    .filter(
      (s) => s.kind !== 'workflow' && (s.status === 'waiting' || (s.status === 'error' && s.kind !== 'delegated')),
    )
    .toSorted((a, b) => b.last_activity_at - a.last_activity_at);
}

export function selectWorkingSessions(rootSessions: readonly SessionView[]): readonly SessionView[] {
  return rootSessions
    .filter((s) => s.status === 'working' || s.status === 'starting')
    .toSorted((a, b) => b.last_activity_at - a.last_activity_at);
}

export function selectSettledSessions(rootSessions: readonly SessionView[]): readonly SessionView[] {
  return rootSessions.filter((s) => s.status === 'settled').toSorted((a, b) => b.last_activity_at - a.last_activity_at);
}

export function selectDelegatedSessions(sessions: readonly SessionView[]): readonly SessionView[] {
  return sessions
    .filter((s) => s.kind === 'delegated' && s.status !== 'settled')
    .toSorted((a, b) => {
      const aActive = a.delegation?.state === 'running' || a.delegation?.state === 'queued' ? 1 : 0;
      const bActive = b.delegation?.state === 'running' || b.delegation?.state === 'queued' ? 1 : 0;
      if (aActive !== bActive) return bActive - aActive;
      return b.last_activity_at - a.last_activity_at;
    });
}

export function projectMonogram(name: string): string {
  const alnum = name.replaceAll(/[^a-z0-9]/giu, '');
  if (alnum.length >= 2) return alnum.slice(0, 2).toUpperCase();
  if (alnum.length === 1) return alnum.toUpperCase();
  return '??';
}

const PROJECT_TONES: readonly ProjectBadgeTone[] = ['info', 'accent', 'ok', 'warn'];

export function projectTone(key: string): ProjectBadgeTone {
  let hash = 0;
  for (let i = 0; i < key.length; i += 1) {
    hash = (hash * 31 + (key.codePointAt(i) ?? 0)) % 2_147_483_647;
  }
  return PROJECT_TONES[Math.abs(hash) % PROJECT_TONES.length] ?? 'info';
}

/** A rail filter on how a session was left, next to the project filter. */
export type RailStateFilter = 'compacted';

export function isCompacted(session: SessionView): boolean {
  return session.compacted_at !== undefined;
}

export function filterByRailState(
  sessions: readonly SessionView[],
  filter: RailStateFilter | null,
): readonly SessionView[] {
  return filter === null ? sessions : sessions.filter((s) => isCompacted(s));
}

/** Returns idle root sessions in flat chronological order (most recent first); waiting/working/settled live in their dedicated drawers. */
export function selectFlatSessions(
  rootSessions: readonly SessionView[],
  projectFilter: string | null,
): readonly SessionView[] {
  return rootSessions
    .filter((s) => s.status === 'idle' && (projectFilter === null || s.project_id === projectFilter))
    .toSorted((a, b) => b.last_activity_at - a.last_activity_at);
}

/** Filters a session list by a case-insensitive substring matching title, branch, profile, or project name. */
export function filterSessionsByQuery(
  sessions: readonly SessionView[],
  projectNameFor: (projectId: string) => string | undefined,
  query: string,
): readonly SessionView[] {
  const q = query.trim().toLowerCase();
  if (q === '') return sessions;
  return sessions.filter((s) => {
    const proj = projectNameFor(s.project_id) ?? '';
    return (
      s.title.toLowerCase().includes(q) ||
      proj.toLowerCase().includes(q) ||
      s.profile_name.toLowerCase().includes(q) ||
      sessionWorkLabel(s).toLowerCase().includes(q)
    );
  });
}

export function groupIdleByProject(
  projects: readonly ProjectRecord[],
  rootSessions: readonly SessionView[],
): readonly ProjectGroup[] {
  const byProject = new Map<string, SessionView[]>();
  for (const session of rootSessions) {
    if (session.status !== 'idle') continue;
    const list = byProject.get(session.project_id) ?? [];
    list.push(session);
    byProject.set(session.project_id, list);
  }
  const groups: readonly ProjectGroup[] = projects.map((project) => ({
    project,
    sessions: (byProject.get(project.id) ?? []).toSorted((a, b) => b.last_activity_at - a.last_activity_at),
  }));
  return groups.toSorted((a, b) => (b.sessions[0]?.last_activity_at ?? 0) - (a.sessions[0]?.last_activity_at ?? 0));
}

/** Moves `id` to the front of a most-recent-first list, without duplicates. */
export function touchRecent(list: readonly string[], id: string): readonly string[] {
  return [id, ...list.filter((item) => item !== id)];
}

/**
 * Live sessions that keep a mounted browser terminal: the one on screen (`activeId`) plus the
 * most recently shown others, at most `max` in total. Dead sessions never take a slot. The
 * result follows `liveIds` order so already-mounted terminals never move in the DOM.
 */
export function selectMountedTerminals(
  liveIds: readonly string[],
  recentIds: readonly string[],
  activeId: string | null,
  max: number,
): readonly string[] {
  const live = new Set(liveIds);
  const ordered = activeId === null ? recentIds : touchRecent(recentIds, activeId);
  const keep = new Set(ordered.filter((id) => live.has(id)).slice(0, max));
  return liveIds.filter((id) => keep.has(id));
}

export function groupChildrenByParent(sessions: readonly SessionView[]): ReadonlyMap<string, readonly SessionView[]> {
  const map = new Map<string, SessionView[]>();
  for (const session of sessions) {
    if (session.parent_session_id === null) continue;
    const list = map.get(session.parent_session_id) ?? [];
    list.push(session);
    map.set(session.parent_session_id, list);
  }
  return map;
}

export function upsertSession(list: readonly SessionView[], session: SessionView): readonly SessionView[] {
  const idx = list.findIndex((item) => item.id === session.id);
  if (idx === -1) return [session, ...list];
  const next = [...list];
  next[idx] = session;
  return next;
}

export function upsertProject(list: readonly ProjectRecord[], project: ProjectRecord): readonly ProjectRecord[] {
  const exists = list.some((item) => item.id === project.id);
  const next = exists ? list.map((p) => (p.id === project.id ? project : p)) : [...list, project];
  return next.toSorted((a, b) => a.name.localeCompare(b.name));
}

export function upsertProfile(list: readonly ProfilePublic[], profile: ProfilePublic): readonly ProfilePublic[] {
  const exists = list.some((item) => item.name === profile.name);
  const next = exists ? list.map((p) => (p.name === profile.name ? profile : p)) : [...list, profile];
  return next.toSorted((a, b) => a.name.localeCompare(b.name));
}

export function mergeSessions(list: readonly SessionView[], incoming: readonly SessionView[]): readonly SessionView[] {
  if (incoming.length === 0) return list;
  const byId = new Map(list.map((s) => [s.id, s]));
  for (const item of incoming) {
    byId.set(item.id, item);
  }
  return [...byId.values()].toSorted((a, b) => b.last_activity_at - a.last_activity_at);
}

export function omitKey<T>(record: Readonly<Record<string, T>>, key: string): Readonly<Record<string, T>> {
  const next: Record<string, T> = {};
  for (const [k, v] of Object.entries(record)) {
    if (k !== key) next[k] = v;
  }
  return next;
}

function profileSuffixBadge(profile: ProfilePublic): string | null {
  const numMatch = /(\d+)$/u.exec(profile.name) ?? /(\d+)$/u.exec(profile.label);
  if (numMatch?.[1] !== undefined) return numMatch[1].slice(-2);
  const prefix = profile.harness.toLowerCase();
  const lowered = profile.name.toLowerCase();
  const rest = lowered.startsWith(prefix) ? profile.name.slice(prefix.length).replace(/^[-_\s]+/u, '') : profile.name;
  const first = rest.charAt(0);
  return first === '' ? null : first.toUpperCase();
}

/**
 * Compact 1–2 char badges (`A`, `1`, `2`, …) on harness icons.
 * Explicit `profile.badge` is always shown; otherwise, when 2+ profiles share a harness,
 * secondary profiles get an auto-derived suffix badge (or 1-based numbering on collision).
 */
export function buildProfileBadges(profiles: readonly ProfilePublic[]): ReadonlyMap<string, string> {
  const badges = new Map<string, string>();
  const byHarness = new Map<string, ProfilePublic[]>();
  for (const profile of profiles) {
    const explicit = profile.badge?.trim().toUpperCase();
    if (explicit !== undefined && explicit !== '') badges.set(profile.name, explicit.slice(0, 2));
    const group = byHarness.get(profile.harness) ?? [];
    group.push(profile);
    byHarness.set(profile.harness, group);
  }
  for (const group of byHarness.values()) {
    if (group.length <= 1) continue;
    const autoGroup = group.filter((p) => !badges.has(p.name));
    if (autoGroup.length === 0) continue;
    const claimed = new Set(group.map((p) => badges.get(p.name)).filter((v): v is string => v !== undefined));
    const raw = autoGroup.map((profile) => profileSuffixBadge(profile));
    const nonNull = raw.filter((v): v is string => v !== null);
    const hasCollision = nonNull.some((b) => claimed.has(b)) || new Set(nonNull).size !== nonNull.length;
    const distinct = !hasCollision && raw.length - nonNull.length <= 1;
    let nextNum = 1;
    for (const [idx, profile] of autoGroup.entries()) {
      if (distinct) {
        const badge = raw[idx];
        if (badge !== null && badge !== undefined) badges.set(profile.name, badge);
      } else {
        while (claimed.has(String(nextNum))) nextNum += 1;
        badges.set(profile.name, String(nextNum));
        claimed.add(String(nextNum));
        nextNum += 1;
      }
    }
  }
  return badges;
}

export const DEFAULT_UI_PUBLIC = {
  theme: 'dark',
  register: 'default',
  font_size: 14,
  font_family: 'Cascadia Mono',
  line_height: 1,
  renderer: 'webgl',
} as const;

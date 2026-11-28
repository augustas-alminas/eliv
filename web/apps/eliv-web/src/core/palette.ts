import { sessionWorkLabel } from './status';
import type { SessionView } from './types';

/** Settled sessions past this many, most recent first, stay out of the palette; the rail still lists them all. */
export const PALETTE_SETTLED_LIMIT = 30;

export interface SessionJumpEntry {
  readonly sessionId: string;
  readonly label: string;
  readonly group: 'Sessions' | 'Settled';
  /** Extra words the palette also matches: project, profile, harness and branch. */
  readonly words: readonly string[];
}

function jumpEntry(
  session: SessionView,
  group: SessionJumpEntry['group'],
  projectName: (projectId: string) => string | undefined,
): SessionJumpEntry {
  const project = projectName(session.project_id) ?? session.project_id;
  return {
    sessionId: session.id,
    label: `${session.title} · ${project}`,
    group,
    words: [project, session.profile_name, session.harness, sessionWorkLabel(session)].filter((word) => word !== ''),
  };
}

/**
 * Sessions the palette can jump to: open ones by latest activity, then the most recent settled ones. The session
 * already on screen is left out.
 */
export function sessionJumpEntries(
  sessions: readonly SessionView[],
  projectName: (projectId: string) => string | undefined,
  currentId: string | null,
): readonly SessionJumpEntry[] {
  const byActivity = sessions
    .filter((session) => session.id !== currentId)
    .toSorted((a, b) => b.last_activity_at - a.last_activity_at);
  const open = byActivity.filter((session) => session.status !== 'settled');
  const settled = byActivity.filter((session) => session.status === 'settled').slice(0, PALETTE_SETTLED_LIMIT);
  return [
    ...open.map((session) => jumpEntry(session, 'Sessions', projectName)),
    ...settled.map((session) => jumpEntry(session, 'Settled', projectName)),
  ];
}

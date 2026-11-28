/* oxlint-disable prefer-readonly-parameter-types -- watchPrs calls the live API client */
import type { ApiClient } from './api';
import type { PullRequest, SessionView } from './types';

/** How often Overview asks the daemon to refresh open pull requests (matches the daemon's Viewed TTL). */
const PRS_REFRESH_MS = 120_000;

/** A session that owns one or more currently open (or draft) pull requests. */
export interface SessionWithOpenPrs {
  readonly session: SessionView;
  readonly prs: readonly PullRequest[];
}

export interface PrReviewBadge {
  readonly label: string;
  readonly tone: 'neutral' | 'ok' | 'warn';
}

export function isOwnOpenPullRequest(pr: PullRequest): boolean {
  return pr.own && (pr.state === 'open' || pr.state === 'draft');
}

/** High-signal badge beside an open PR: blockers first, then draft or approval; `null` for plain open / unreviewed. */
export function prReviewBadge(pr: PullRequest): PrReviewBadge | null {
  if (pr.review === 'changes_requested') return { label: 'Changes requested', tone: 'warn' };
  if (pr.state === 'draft') return { label: 'Draft', tone: 'neutral' };
  if (pr.review === 'approved') return { label: 'Approved', tone: 'ok' };
  return null;
}

function outranks(candidate: SessionView, current: SessionView): boolean {
  const candRoot = candidate.parent_session_id === null ? 1 : 0;
  const curRoot = current.parent_session_id === null ? 1 : 0;
  if (candRoot !== curRoot) return candRoot > curRoot;
  return candidate.last_activity_at > current.last_activity_at;
}

/**
 * Selects sessions that own at least one open/draft PR (settled sessions included so you can resume them if CI or
 * review needs attention). Each open PR URL is claimed by its most recently active root session so repeated sessions on
 * one branch don't duplicate the same PR; a session with several open PRs appears once with all of them.
 */
export function selectSessionsWithOpenPrs(sessions: readonly SessionView[]): readonly SessionWithOpenPrs[] {
  const prOwners = new Map<string, { readonly session: SessionView; readonly pr: PullRequest }>();
  for (const session of sessions) {
    for (const pr of session.prs ?? []) {
      if (!isOwnOpenPullRequest(pr)) continue;
      const seen = prOwners.get(pr.url);
      if (seen === undefined || outranks(session, seen.session)) {
        prOwners.set(pr.url, { session, pr });
      }
    }
  }

  const bySession = new Map<string, { readonly session: SessionView; readonly prs: PullRequest[] }>();
  for (const { session, pr } of prOwners.values()) {
    const entry = bySession.get(session.id) ?? { session, prs: [] };
    entry.prs.push(pr);
    bySession.set(session.id, entry);
  }

  const rows: SessionWithOpenPrs[] = [];
  for (const { session, prs } of bySession.values()) {
    prs.sort((a, b) => b.updated_at.localeCompare(a.updated_at));
    rows.push({ session, prs });
  }

  return rows.toSorted((a, b) => {
    const aUpdated = a.prs[0]?.updated_at ?? '';
    const bUpdated = b.prs[0]?.updated_at ?? '';
    return bUpdated.localeCompare(aUpdated) || b.session.last_activity_at - a.session.last_activity_at;
  });
}

/** Asks the daemon to refresh open pull requests now and every two minutes; returns the cleanup function. */
export function watchPrs(api: ApiClient): () => void {
  const refresh = (): void => {
    api.refreshPrs().catch(() => null);
  };
  refresh();
  const timer = setInterval(refresh, PRS_REFRESH_MS);
  return () => {
    clearInterval(timer);
  };
}

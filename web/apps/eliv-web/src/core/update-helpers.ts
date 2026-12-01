import type { SessionView } from './types';

export interface LiveSessionBreakdown {
  readonly busy: readonly SessionView[];
  readonly idle: readonly SessionView[];
  readonly workingCount: number;
  readonly waitingCount: number;
  readonly shellCount: number;
  readonly total: number;
}

const DATE_FMT = new Intl.DateTimeFormat('en-US', { month: 'short', day: 'numeric', year: 'numeric' });
const WHATS_CHANGED_HEADING = /^##\s+what['’]s\s+changed\s*$/imu;
const BOILERPLATE_SECTION = /(?:^|\n)##\s+(?:downloads|verification)\b[^\n]*\n[\s\S]*?(?=\n##\s|$)/giu;
const HTML_COMMENT = /<!--[\s\S]*?-->/gu;

/** Extracts clean user-facing Markdown highlights, dropping HTML comments and GitHub download/verification boilerplate. */
export function extractReleaseHighlights(raw: string): string {
  const withoutComments = raw.replaceAll('\r\n', '\n').replaceAll(HTML_COMMENT, '').trim();
  if (withoutComments === '') return '';

  const match = WHATS_CHANGED_HEADING.exec(withoutComments);
  if (match !== null) {
    const after = withoutComments.slice(match.index + match[0].length);
    const nextHeading = /\n##\s+/u.exec(after);
    const section = nextHeading === null ? after : after.slice(0, nextHeading.index);
    return section.trim();
  }

  return withoutComments.replaceAll(BOILERPLATE_SECTION, '').trim();
}

export function formatUpdateBytes(bytes: number): string {
  const safe = Math.max(0, bytes);
  if (safe < 1024) return `${String(Math.round(safe))} B`;
  if (safe < 1024 * 1024) return `${String(Math.round(safe / 1024))} KB`;
  return `${(safe / (1024 * 1024)).toFixed(1)} MB`;
}

export function formatDownloadProgress(downloaded: number, total: number | null): string {
  if (total !== null && total > 0) {
    const pct = Math.min(100, Math.round((downloaded / total) * 100));
    return `${formatUpdateBytes(downloaded)} / ${formatUpdateBytes(total)} (${String(pct)}%)`;
  }
  return downloaded > 0 ? formatUpdateBytes(downloaded) : 'Starting download…';
}

/** Parses RFC3339 or `time::OffsetDateTime` date strings into a readable short date (e.g. `Dec 1, 2026`). */
export function formatReleaseDate(raw: string | null): string | null {
  if (raw === null) return null;
  const trimmed = raw.trim();
  if (trimmed === '') return null;
  const iso = trimmed.includes('T')
    ? trimmed
    : trimmed.replace(
        /^(\d{4}-\d{2}-\d{2})\s+(\d{2}:\d{2}:\d{2})(?:\.\d+)?\s+([+-]\d{2}:\d{2})(?::\d{2})?$/u,
        '$1T$2$3',
      );
  const parsed = Date.parse(iso);
  if (Number.isNaN(parsed)) return null;
  return DATE_FMT.format(new Date(parsed));
}

export function formatLastChecked(ts: number | null, nowMs = Date.now()): string | null {
  if (ts === null) return null;
  const diff = Math.max(0, nowMs - ts);
  if (diff < 45_000) return 'just now';
  if (diff < 3_600_000) return `${String(Math.max(1, Math.round(diff / 60_000)))}m ago`;
  if (diff < 86_400_000) return `${String(Math.max(1, Math.round(diff / 3_600_000)))}h ago`;
  return DATE_FMT.format(new Date(ts));
}

/** Splits live PTY sessions into active/shell sessions needing confirmation (waiting, working/starting, live shells) vs idle agent sessions. */
export function classifyLiveSessions(sessions: readonly SessionView[]): LiveSessionBreakdown {
  const waiting: SessionView[] = [];
  const working: SessionView[] = [];
  const shells: SessionView[] = [];
  const idle: SessionView[] = [];
  for (const session of sessions) {
    if (!session.pty_alive) continue;
    if (session.status === 'waiting') {
      waiting.push(session);
    } else if (session.status === 'working' || session.status === 'starting') {
      working.push(session);
    } else if (session.harness === 'shell') {
      shells.push(session);
    } else {
      idle.push(session);
    }
  }
  const busy = [...waiting, ...working, ...shells];
  return {
    busy,
    idle,
    workingCount: working.length,
    waitingCount: waiting.length,
    shellCount: shells.length,
    total: busy.length + idle.length,
  };
}

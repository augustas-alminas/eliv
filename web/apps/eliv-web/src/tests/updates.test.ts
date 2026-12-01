import { describe, expect, it } from 'vitest';
import {
  classifyLiveSessions,
  DesktopUpdateStore,
  extractReleaseHighlights,
  formatDownloadProgress,
  formatLastChecked,
  formatReleaseDate,
  formatUpdateBytes,
  parseDesktopUpdateProgress,
  type DesktopUpdateCheck,
  type DesktopUpdateDownload,
  type DesktopUpdateTransport,
  type SessionView,
} from '$core';

function makeSession(overrides: Readonly<Partial<SessionView>> = {}): SessionView {
  return {
    id: 's1',
    project_id: 'p1',
    profile_name: 'claude',
    harness: 'claude',
    kind: 'interactive',
    parent_session_id: null,
    title: 'Fix updater',
    title_source: 'user',
    status: 'idle',
    cwd: 'C:/workspace/eliv',
    git_branch: null,
    git_dirty_files: null,
    git_insertions: null,
    git_deletions: null,
    native_session_id: null,
    transcript_path: null,
    exit_code: null,
    error_message: null,
    created_at: 0,
    updated_at: 0,
    last_activity_at: 0,
    settled_at: null,
    pty_alive: true,
    delegation: null,
    ...overrides,
  };
}

function makeTransport(overrides: Readonly<Partial<DesktopUpdateTransport>> = {}): DesktopUpdateTransport {
  return {
    isDesktopHost: () => true,
    check: () => Promise.resolve({ status: 'up_to_date', current_version: '0.1.2', channel: 'stable' }),
    download: () => Promise.resolve({ version: '0.1.3', channel: 'stable', bytes_len: 1024 }),
    apply: () => Promise.resolve(),
    ...overrides,
  };
}

function nextTick(): Promise<void> {
  return new Promise((resolve) => {
    setTimeout(() => {
      resolve();
    }, 0);
  });
}

describe('extractReleaseHighlights', () => {
  it('extracts What’s Changed highlights and strips HTML comments and Downloads/Verification boilerplate', () => {
    const raw = `## What's Changed

<!-- Add release highlights before publishing -->

- Titlebar update popover with rendered Markdown notes
- Background auto-download with live progress

## Downloads (Windows x64)

- **Desktop installer:** \`ELIV_0.1.3_x64-setup.exe\`

## Verification

Run \`gh attestation verify\`.`;
    expect(extractReleaseHighlights(raw)).toBe(
      '- Titlebar update popover with rendered Markdown notes\n- Background auto-download with live progress',
    );
  });

  it('returns empty string when only placeholder comments exist under What’s Changed', () => {
    const raw = `## What's Changed\n\n<!-- Add release highlights before publishing -->\n\n## Downloads\n\n- installer`;
    expect(extractReleaseHighlights(raw)).toBe('');
  });

  it('strips Downloads and Verification sections even without a What’s Changed heading', () => {
    const raw = `- Improved terminal rendering\n\n## Downloads\n\n- setup.exe\n\n## Verification\n\n- sha256`;
    expect(extractReleaseHighlights(raw)).toBe('- Improved terminal rendering');
  });
});

describe('update formatting helpers', () => {
  it('formats byte sizes, download progress, release dates, and relative check times', () => {
    expect(formatUpdateBytes(512)).toBe('512 B');
    expect(formatUpdateBytes(64 * 1024)).toBe('64 KB');
    expect(formatUpdateBytes(15.4 * 1024 * 1024)).toBe('15.4 MB');

    expect(formatDownloadProgress(5 * 1024 * 1024, 10 * 1024 * 1024)).toBe('5.0 MB / 10.0 MB (50%)');
    expect(formatDownloadProgress(0, null)).toBe('Starting download…');
    expect(formatDownloadProgress(2048, null)).toBe('2 KB');

    expect(formatReleaseDate('2026-12-01T14:30:00Z')).toBe('Dec 1, 2026');
    expect(formatReleaseDate('2026-12-01 14:30:00.0 +00:00:00')).toBe('Dec 1, 2026');
    expect(formatReleaseDate('not-a-date')).toBeNull();

    const now = Date.UTC(2026, 11, 1, 16, 0, 0);
    expect(formatLastChecked(now - 10_000, now)).toBe('just now');
    expect(formatLastChecked(now - 5 * 60_000, now)).toBe('5m ago');
    expect(formatLastChecked(now - 3 * 3_600_000, now)).toBe('3h ago');
  });

  it('parses update progress payloads defensively', () => {
    expect(parseDesktopUpdateProgress({ version: '0.1.3', downloaded: 500, total: 1000 })).toEqual({
      version: '0.1.3',
      downloaded: 500,
      total: 1000,
    });
    expect(parseDesktopUpdateProgress({ version: '0.1.3', downloaded: 500, total: null })).toEqual({
      version: '0.1.3',
      downloaded: 500,
      total: null,
    });
    expect(parseDesktopUpdateProgress({ version: 123 })).toBeNull();
  });
});

describe('classifyLiveSessions', () => {
  it('prioritizes waiting, working/starting, and live shells before idle agents, and ignores dead PTYs', () => {
    const result = classifyLiveSessions([
      makeSession({ id: 'sh1', harness: 'shell', status: 'idle', pty_alive: true }),
      makeSession({ id: 'w1', status: 'working', pty_alive: true }),
      makeSession({ id: 'start1', status: 'starting', pty_alive: true }),
      makeSession({ id: 'wait1', status: 'waiting', pty_alive: true }),
      makeSession({ id: 'idle1', status: 'idle', pty_alive: true }),
      makeSession({ id: 'dead1', status: 'working', pty_alive: false }),
      makeSession({ id: 'dead-sh', harness: 'shell', status: 'idle', pty_alive: false }),
    ]);
    expect(result.busy.map((s) => s.id)).toEqual(['wait1', 'w1', 'start1', 'sh1']);
    expect(result.idle.map((s) => s.id)).toEqual(['idle1']);
    expect(result.waitingCount).toBe(1);
    expect(result.workingCount).toBe(2);
    expect(result.shellCount).toBe(1);
    expect(result.total).toBe(5);
  });
});

describe('DesktopUpdateStore auto-download', () => {
  it('downloads silently in background and surfaces titlebar pill once ready', async () => {
    let finishDownload!: (res: DesktopUpdateDownload) => void;
    const downloadPromise = new Promise<DesktopUpdateDownload>((resolve) => {
      finishDownload = resolve;
    });
    const available: DesktopUpdateCheck = {
      status: 'available',
      current_version: '0.1.2',
      channel: 'stable',
      version: '0.1.3',
      date: '2026-12-01T14:30:00Z',
      body: '- Faster startup',
      release_url: 'https://github.com/augustas-alminas/eliv/releases/tag/v0.1.3',
    };
    const store = new DesktopUpdateStore(
      makeTransport({
        check: () => Promise.resolve(available),
        download: () => downloadPromise,
      }),
    );

    await store.check(true, true);
    expect(store.status).toBe('downloading');
    expect(store.silentDownload).toBe(true);
    expect(store.showTitlebarPill).toBe(false);

    store.handleProgress({ version: '0.1.3', downloaded: 512, total: 1024 });
    expect(store.progressRatio).toBe(0.5);

    finishDownload({
      version: '0.1.3',
      channel: 'stable',
      date: '2026-12-01T14:30:00Z',
      body: '- Faster startup',
      release_url: 'https://github.com/augustas-alminas/eliv/releases/tag/v0.1.3',
      bytes_len: 1024,
    });
    await downloadPromise;
    await nextTick();

    expect(store.status).toBe('ready');
    expect(store.isReady).toBe(true);
    expect(store.showTitlebarPill).toBe(true);
    expect(store.progressRatio).toBe(1);
  });
});

describe('DesktopUpdateStore silent download fallback', () => {
  it('falls back silently to available when a background auto-download fails', async () => {
    const store = new DesktopUpdateStore(
      makeTransport({
        check: () => Promise.resolve({ status: 'available', current_version: '0.1.2', version: '0.1.3' }),
        download: () => Promise.reject(new Error('offline')),
      }),
    );

    await store.check(true, true);
    await nextTick();

    expect(store.status).toBe('available');
    expect(store.error).toBeNull();
    expect(store.showTitlebarPill).toBe(true);
  });
});

describe('DesktopUpdateStore manual flow and recovery', () => {
  it('supports manual download when auto-download is off and recovers cleanly from apply errors', async () => {
    const store = new DesktopUpdateStore(
      makeTransport({
        check: () =>
          Promise.resolve({
            status: 'available',
            current_version: '0.1.2',
            version: '0.1.3',
            body: '- Manual test',
          }),
        download: () => Promise.resolve({ version: '0.1.3', body: '- Manual test', bytes_len: 2048 }),
        apply: () => Promise.reject(new Error('External eliv serve is running')),
      }),
    );

    await store.check(true, false);
    expect(store.status).toBe('available');
    expect(store.showTitlebarPill).toBe(true);

    const ok = await store.download(false);
    expect(ok).toBe(true);
    expect(store.status).toBe('ready');

    await store.apply();
    expect(store.status).toBe('ready');
    expect(store.error).toBe('External eliv serve is running');
    expect(store.releaseNotes).toBe('- Manual test');
  });
});

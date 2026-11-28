import { describe, expect, it } from 'vitest';
import {
  classifyFileBadge,
  closeFileTabPatch,
  computeWorkbenchWidths,
  diffTabId,
  formatPathBreadcrumb,
  formatTabLabels,
  formatWorkspaceTabLabels,
  openDiffTabPatch,
  openFileTabPatch,
  openTerminalTabPatch,
  pinPreviewTabPatch,
  pruneDeadTerminalTabsPatch,
  renderMarkdownLink,
  resolveActiveTab,
  resolveOpenFiles,
  resolveOpenTabs,
  resolveTerminalKeyOverride,
  shouldGuardStandaloneShortcut,
  splitFileAndLine,
  stripYamlFrontmatter,
  terminalTabId,
  type SessionUiState,
} from '$core';

describe('stripYamlFrontmatter', () => {
  it('strips leading YAML frontmatter with LF or CRLF endings', () => {
    const md = '---\r\ndescription: "Cache notes"\r\ntags:\r\n  - architecture\r\n---\r\n\r\nUpdated the retry policy.';
    expect(stripYamlFrontmatter(md)).toBe('Updated the retry policy.');
  });

  it('strips BOM-prefixed and empty frontmatter', () => {
    expect(stripYamlFrontmatter('\uFEFF---\ntitle: Test\n---\nBody')).toBe('Body');
    expect(stripYamlFrontmatter('---\n---\nBody')).toBe('Body');
  });

  it('leaves regular horizontal rules untouched when interior is prose', () => {
    const md = '---\nNot yaml prose without a colon\n---\nNext paragraph';
    expect(stripYamlFrontmatter(md)).toBe(md);
  });
});

describe('classifyFileBadge and renderMarkdownLink', () => {
  it('recognizes file extensions even with line numbers or anchors', () => {
    expect(classifyFileBadge('docs/design.md')).toEqual({ label: 'M↓', tone: 'md' });
    expect(classifyFileBadge('src/routes.rs:42:5')).toEqual({ label: 'RS', tone: 'code' });
    expect(classifyFileBadge('docs/page.html#L10')).toEqual({ label: '<>', tone: 'web' });
    expect(classifyFileBadge('config.toml')).toEqual({ label: '{}', tone: 'data' });
    expect(classifyFileBadge('2026-04-12-cache-eviction-notes')).toBeNull();
  });

  it('renders distinct external and local file links with file-type badges', () => {
    const local = renderMarkdownLink('reports/summary.md', 'cache-eviction-summary');
    expect(local).toContain('class="eliv-link-file"');
    expect(local).toContain('data-eliv-link="reports/summary.md"');
    expect(local).toContain('class="eliv-file-badge" data-tone="md"');
    expect(local).toContain('M↓');

    const external = renderMarkdownLink('https://example.com', 'Example');
    expect(external).toContain('class="eliv-link-ext"');
    expect(external).toContain('target="_blank"');
    expect(external).not.toContain('data-eliv-link');
  });

  it('normalizes drive-rooted Windows paths with leading slash in splitFileAndLine', () => {
    expect(splitFileAndLine('/C:/workspace/sample/brief.md:14')).toEqual({
      path: 'C:/workspace/sample/brief.md',
      line: 14,
    });
  });
});

describe('tab labels and breadcrumbs', () => {
  it('disambiguates duplicate basenames with parent folder', () => {
    const labels = formatTabLabels(['src/preview/index.ts', 'src/transcript/index.ts', 'README.md']);
    expect(labels.get('src/preview/index.ts')).toBe('index.ts · preview');
    expect(labels.get('src/transcript/index.ts')).toBe('index.ts · transcript');
    expect(labels.get('readme.md')).toBe('README.md');
  });

  it('formats breadcrumbs across POSIX and Windows paths', () => {
    expect(formatPathBreadcrumb('repos\\cedar-app\\docs\\guide.md')).toEqual([
      'repos',
      'cedar-app',
      'docs',
      'guide.md',
    ]);
  });
});

describe('workspace tabs state transitions', () => {
  it('migrates legacy activeFile and opens/closes file and diff tabs cleanly', () => {
    const legacy: SessionUiState = { previewOpen: true, previewWide: false, activeFile: 'docs/a.md', touchedAt: 1 };
    expect(resolveOpenFiles(legacy)).toEqual(['docs/a.md']);

    const stateTwo: SessionUiState = { ...legacy, ...openFileTabPatch(legacy, 'docs/b.md', 12) };
    expect(resolveOpenFiles(stateTwo)).toEqual(['docs/a.md', 'docs/b.md']);
    expect(resolveActiveTab(stateTwo)).toEqual({ kind: 'file', id: 'docs/b.md', path: 'docs/b.md', line: 12 });

    const stateThree: SessionUiState = {
      ...stateTwo,
      ...openDiffTabPatch(stateTwo, {
        repoRoot: 'C:/workspace/proj/worktrees/auth/engine',
        repoLabel: 'worktrees/auth/engine',
        relPath: 'src/cache.ts',
        filePath: 'C:/workspace/proj/worktrees/auth/engine/src/cache.ts',
        mode: 'branch',
        baseRef: 'origin/staging',
      }),
    };
    const expectedDiffId = diffTabId('C:/workspace/proj/worktrees/auth/engine', 'src/cache.ts');
    expect(resolveOpenTabs(stateThree)).toHaveLength(3);
    expect(resolveActiveTab(stateThree)?.id).toBe(expectedDiffId);

    const afterDiff: SessionUiState = { ...stateThree, ...closeFileTabPatch(stateThree, expectedDiffId) };
    const afterB: SessionUiState = { ...afterDiff, ...closeFileTabPatch(afterDiff, 'docs/b.md') };
    expect(resolveOpenFiles(afterB)).toEqual(['docs/a.md']);
    expect(closeFileTabPatch(afterB, 'docs/a.md')).toEqual({ openTabs: [], activeTabId: null });
  });
});

describe('transient preview tabs', () => {
  it('replaces transient preview tabs until pinned, then opens next preview beside them', () => {
    const first: SessionUiState = {
      previewOpen: true,
      previewWide: false,
      ...openFileTabPatch(undefined, 'src/a.ts', null, null, true),
      touchedAt: 1,
    };
    expect(resolveOpenTabs(first)).toEqual([
      { kind: 'file', id: 'src/a.ts', path: 'src/a.ts', line: null, preview: true },
    ]);

    const replaced: SessionUiState = { ...first, ...openFileTabPatch(first, 'src/b.ts', null, null, true) };
    expect(resolveOpenFiles(replaced)).toEqual(['src/b.ts']);

    const pinPatch = pinPreviewTabPatch(replaced, 'src/b.ts');
    expect(pinPatch).not.toBeNull();
    const pinned: SessionUiState = { ...replaced, ...pinPatch };
    expect(resolveActiveTab(pinned)?.preview).toBeUndefined();

    const alongside: SessionUiState = { ...pinned, ...openFileTabPatch(pinned, 'src/c.ts', null, null, true) };
    expect(resolveOpenFiles(alongside)).toEqual(['src/b.ts', 'src/c.ts']);
  });
});

describe('relative-to-canonical tab upgrades', () => {
  it('upgrades a relative tab in place when the canonical absolute path arrives without duplicating tabs', () => {
    const first = openFileTabPatch(undefined, 'repos/docs/overview.md', null);
    const ui: SessionUiState = { previewOpen: true, previewWide: false, ...first, touchedAt: 1 };
    const uiCanon: SessionUiState = {
      ...ui,
      ...openFileTabPatch(ui, 'C:/workspace/proj/repos/docs/overview.md', null),
    };
    expect(resolveOpenFiles(uiCanon)).toEqual(['C:/workspace/proj/repos/docs/overview.md']);

    const uiRel: SessionUiState = { ...uiCanon, ...openFileTabPatch(uiCanon, 'repos/docs/overview.md', 5) };
    expect(resolveOpenFiles(uiRel)).toEqual(['C:/workspace/proj/repos/docs/overview.md']);
    expect(resolveActiveTab(uiRel)).toEqual({
      kind: 'file',
      id: 'C:/workspace/proj/repos/docs/overview.md',
      path: 'C:/workspace/proj/repos/docs/overview.md',
      line: 5,
    });

    const tildeFirst = openFileTabPatch(undefined, '~/.gemini/brain/shot.png', null);
    const tildeUi: SessionUiState = { previewOpen: true, previewWide: false, ...tildeFirst, touchedAt: 1 };
    const tildeCanon: SessionUiState = {
      ...tildeUi,
      ...openFileTabPatch(tildeUi, 'C:/Users/me/.gemini/brain/shot.png', null),
    };
    expect(resolveOpenFiles(tildeCanon)).toEqual(['C:/Users/me/.gemini/brain/shot.png']);
  });
});

describe('computeWorkbenchWidths responsive clamping', () => {
  it('keeps stored widths on wide viewports and never crushes center or overflows narrow windows', () => {
    const wide = computeWorkbenchWidths({
      viewport: 1600,
      railOpen: true,
      railWidth: 272,
      previewOpen: true,
      previewWidth: 460,
      previewWide: false,
      sessionOpen: true,
    });
    expect(wide).toEqual({ left: 272, right: 460, session: 280 });
    const expanded = computeWorkbenchWidths({
      viewport: 1600,
      railOpen: true,
      railWidth: 272,
      previewOpen: true,
      previewWidth: 460,
      previewWide: true,
      sessionOpen: true,
    });
    expect(expanded.right).toBeGreaterThan(wide.right + 150);

    const shrunk = computeWorkbenchWidths({
      viewport: 860,
      railOpen: true,
      railWidth: 272,
      previewOpen: true,
      previewWidth: 900,
      previewWide: false,
      sessionOpen: false,
    });
    expect(shrunk.left + shrunk.right + shrunk.session).toBeLessThan(860);
    expect(860 - shrunk.left - shrunk.right - shrunk.session).toBeGreaterThanOrEqual(240);
    expect(shrunk.right).toBeGreaterThanOrEqual(240);

    const fourColTight = computeWorkbenchWidths({
      viewport: 1024,
      railOpen: true,
      railWidth: 272,
      previewOpen: true,
      previewWidth: 600,
      previewWide: false,
      sessionOpen: true,
    });
    expect(fourColTight.left + fourColTight.right + fourColTight.session).toBeLessThan(1024);
    expect(1024 - fourColTight.left - fourColTight.right - fourColTight.session).toBeGreaterThanOrEqual(240);
  });
});

function makeShortcutKey(
  k: string,
  mods?: Readonly<Partial<{ ctrlKey: boolean; metaKey: boolean; altKey: boolean; shiftKey: boolean }>>,
) {
  return {
    key: k,
    ctrlKey: true,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    ...mods,
  };
}

describe('shouldGuardStandaloneShortcut', () => {
  it('guards stray Ctrl+W/T/N/R only in standalone mode and preserves Ctrl+Shift+R and normal keys', () => {
    expect(shouldGuardStandaloneShortcut(makeShortcutKey('w'), true)).toBe(true);
    expect(shouldGuardStandaloneShortcut(makeShortcutKey('t'), true)).toBe(true);
    expect(shouldGuardStandaloneShortcut(makeShortcutKey('n'), true)).toBe(true);
    expect(shouldGuardStandaloneShortcut(makeShortcutKey('r'), true)).toBe(true);
    expect(shouldGuardStandaloneShortcut(makeShortcutKey('T', { shiftKey: true }), true)).toBe(true);

    expect(shouldGuardStandaloneShortcut(makeShortcutKey('w'), false)).toBe(false);
    expect(shouldGuardStandaloneShortcut(makeShortcutKey('R', { shiftKey: true }), true)).toBe(false);
    expect(shouldGuardStandaloneShortcut(makeShortcutKey('c'), true)).toBe(false);
    expect(shouldGuardStandaloneShortcut(makeShortcutKey('w', { altKey: true }), true)).toBe(false);
  });
});

describe('companion side terminal tabs and Ctrl+` shortcut', () => {
  it('opens, disambiguates duplicate titles, and prunes dead terminal tabs cleanly', () => {
    const first = openTerminalTabPatch(undefined, {
      ptyId: 'term-1',
      title: 'Shell · repo',
      cwd: 'C:/workspace/repo',
    });
    expect(first.activeTabId).toBe(terminalTabId('term-1'));

    const ui1: SessionUiState = { previewOpen: true, previewWide: false, ...first, touchedAt: 1 };
    const ui2: SessionUiState = {
      ...ui1,
      ...openTerminalTabPatch(ui1, { ptyId: 'term-2', title: 'Shell · repo', cwd: 'C:/workspace/repo' }),
    };
    const labels = formatWorkspaceTabLabels(resolveOpenTabs(ui2));
    expect(labels.get(terminalTabId('term-1'))).toBe('Shell · repo');
    expect(labels.get(terminalTabId('term-2'))).toBe('Shell · repo (2)');

    const pruned = pruneDeadTerminalTabsPatch(ui2, ['term-1']);
    expect(pruned).not.toBeNull();
    expect(pruned?.openTabs?.map((t) => t.id)).toEqual([terminalTabId('term-1')]);
    expect(pruned?.activeTabId).toBe(terminalTabId('term-1'));

    const allDead = pruneDeadTerminalTabsPatch(ui2, []);
    expect(allDead).toEqual({ openTabs: [], activeTabId: null, previewOpen: false });
  });

  it('bubbles Ctrl+` out of both agent and shell terminals so the workbench toggles the side terminal', () => {
    const chord = {
      type: 'keydown',
      key: '`',
      code: 'Backquote',
      ctrlKey: true,
      metaKey: false,
      altKey: false,
      shiftKey: false,
    };
    expect(resolveTerminalKeyOverride(chord, 'claude')).toEqual({ action: 'bubble' });
    expect(resolveTerminalKeyOverride(chord, 'shell')).toEqual({ action: 'bubble' });
  });
});

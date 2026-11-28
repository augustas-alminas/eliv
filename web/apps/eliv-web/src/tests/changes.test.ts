/* oxlint-disable prefer-readonly-parameter-types -- maps over plain test fixtures */
import { describe, expect, it } from 'vitest';
import { branchAddsInfo, groupByTask, projectRelativePath, repoDisplayName, trailingDir } from '$core';

describe('groupByTask', () => {
  it('groups repos under their task in first-appearance order, untasked repos together after every task', () => {
    const repos = [
      { name: 'docs', task: null },
      { name: 'engine', task: 'billing' },
      { name: 'cli', task: 'billing' },
      { name: 'desktop', task: 'auth' },
    ];
    expect(groupByTask(repos).map((g) => [g.task, g.items.map((r) => r.name)])).toEqual([
      ['billing', ['engine', 'cli']],
      ['auth', ['desktop']],
      [null, ['docs']],
    ]);
  });
});

describe('repo names and branches in Changes', () => {
  it('names a repo by its folder under a task heading, else by its label without the container folder', () => {
    expect(repoDisplayName('worktrees/billing/cedar-engine', 'billing')).toBe('cedar-engine');
    expect(repoDisplayName('repos/handbook', null)).toBe('repos/handbook'.replace('repos/', ''));
    expect(repoDisplayName('eliv', null)).toBe('eliv');
  });

  it("hides a task's own branch under its heading and keeps any other branch", () => {
    expect(branchAddsInfo('feat/billing', 'billing')).toBe(false);
    expect(branchAddsInfo('billing', 'billing')).toBe(false);
    expect(branchAddsInfo('feature/other', 'billing')).toBe(true);
    expect(branchAddsInfo('main', null)).toBe(true);
    expect(branchAddsInfo(null, null)).toBe(false);
  });
});

describe('path helpers', () => {
  it('keeps the folders nearest a file, which tell siblings apart', () => {
    expect(trailingDir('.claude/skills/lint')).toBe('…/skills/lint');
    expect(trailingDir('.claude\\skills\\deploy')).toBe('…/skills/deploy');
    expect(trailingDir('docs')).toBe('docs');
    expect(trailingDir('a/b')).toBe('a/b');
  });

  it('reads a path relative to the project root, case-insensitively', () => {
    expect(projectRelativePath('C:\\workspace\\North', 'C:/workspace/north')).toBe('');
    expect(projectRelativePath('C:/workspace/North/worktrees/billing/engine', 'C:\\workspace\\North\\')).toBe(
      'worktrees/billing/engine',
    );
    expect(projectRelativePath('E:/elsewhere', 'C:/workspace/North')).toBeNull();
  });
});

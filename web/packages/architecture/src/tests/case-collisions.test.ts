import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterAll, describe, expect, it } from 'vitest';
import { readCaseCollisions } from '../core/case-collisions';
import { apps } from '../core/surfaces';

/**
 * A file is the same file on every disk. A component beside a control of its own name passes every check on a
 * case-sensitive disk and breaks type checking and lint on Windows; this scan sees it from any disk.
 */

const WORKSPACE = fileURLToPath(new URL('../../../../', import.meta.url));

describe('the scanner, on files it writes itself', () => {
  const root = mkdtempSync(join(tmpdir(), 'case-collisions-'));
  afterAll(() => {
    rmSync(root, { recursive: true, force: true });
  });

  const write = (path: string, text: string): void => {
    mkdirSync(join(root, path, '..'), { recursive: true });
    writeFileSync(join(root, path), text);
  };
  write('a/Split.svelte', '<script lang="ts">import { SplitControl } from \'./split.svelte\';</script>');
  write('a/split.svelte.ts', 'export class SplitControl {}');
  write('b/LineChart.svelte', '<script lang="ts">import { ChartControl } from \'./chart.svelte\';</script>');
  write('b/chart.svelte.ts', 'export class ChartControl {}');
  write('b/index.ts', "export { default as LineChart } from './LineChart.svelte';");
  write('c/Button.svelte', '<button></button>');
  write('c/index.ts', "export { default as Button } from './button.svelte';");

  const { sharedNames, miscased, examined } = readCaseCollisions(root, [root]);

  it('finds a component beside a control of its own name', () => {
    expect(sharedNames).toEqual([{ dir: 'a', component: 'Split.svelte', control: 'split.svelte.ts' }]);
  });

  it('finds an import that names its file in the wrong case', () => {
    expect(miscased).toContainEqual({ file: 'c/index.ts', specifier: './button.svelte', twin: 'Button.svelte' });
  });

  it('passes an exact name, and a control imported without its extension when nothing shares its name', () => {
    expect(examined).toBe(4);
    expect(miscased.map((found) => found.file)).not.toContain('b/LineChart.svelte');
    expect(miscased.map((found) => found.file)).not.toContain('b/index.ts');
  });
});

describe('the workspace', () => {
  const dirs = [
    ...apps(WORKSPACE).map((app) => app.src),
    join(WORKSPACE, 'packages/veil-ui/src'),
    join(WORKSPACE, 'packages/veil-graph/src'),
  ];
  const { sharedNames, miscased, examined } = readCaseCollisions(WORKSPACE, dirs);

  it('reads imports in every app and the library, so a silent pass cannot mean an empty scan', () => {
    expect(examined).toBeGreaterThan(100);
  });

  it('gives no control the name of the component beside it', () => {
    const reason = 'controls named as their component — name the control for what it does (split-control.svelte.ts)';
    expect(sharedNames, reason).toEqual([]);
  });

  it('names every imported file in its true case', () => {
    expect(miscased, 'imports naming a file in the wrong case').toEqual([]);
  });
});

import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { apps, readBoundaries } from '../core/surfaces';

/**
 * A surface never reaches into another surface. Sharing moves up instead: logic to the app's
 * `core/`, a component to `veil-ui`. Nothing else can see an import that crosses a boundary.
 *
 * It runs here, once, over every app, because the rule belongs to the workspace rather than to any
 * one app, and an app without a test runner of its own would otherwise go unchecked.
 */

const WORKSPACE = fileURLToPath(new URL('../../../../', import.meta.url));
const found = apps(WORKSPACE);

it('finds the apps to check, so a silent pass cannot mean an empty scan', () => {
  expect(found.map((app) => app.name)).toContain('eliv-web');
});

describe.each(found)('$name', ({ src }) => {
  const boundaries = readBoundaries(src);

  it('has surfaces and imports to check', () => {
    expect(boundaries.surfaces.length).toBeGreaterThan(0);
    expect(boundaries.examined).toBeGreaterThan(0);
  });

  it('keeps every relative import inside its own surface', () => {
    const reason = 'relative imports leaving their surface — share through $core or veil-ui';
    expect(boundaries.escaping, reason).toEqual([]);
  });

  it('resolves every relative import to a file that exists', () => {
    expect(boundaries.broken, 'relative imports pointing at nothing').toEqual([]);
  });

  it('gives every surface an entry point', () => {
    expect(boundaries.unentered, 'surfaces with no index.ts — the only way in from outside').toEqual([]);
  });

  it('keeps tests out of the source they exercise', () => {
    const reason = 'test files sitting beside the source — they belong in a tests/ tree';
    expect(boundaries.besideSource, reason).toEqual([]);
  });
});

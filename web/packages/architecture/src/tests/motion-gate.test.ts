import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterAll, describe, expect, it } from 'vitest';
import { readUngatedMotion } from '../core/motion-gate';
import { apps } from '../core/surfaces';

/**
 * Every motion is still for a reader who asked their system for reduced motion. A motion that forgets to ask plays
 * regardless, and nothing else in the gate can see it.
 */

const WORKSPACE = fileURLToPath(new URL('../../../../', import.meta.url));

/** The scanner's own fixtures: one sheet per case, each named for what it proves. */
function writeSheets(root: string): void {
  const write = (path: string, text: string): void => {
    mkdirSync(join(root, path, '..'), { recursive: true });
    writeFileSync(join(root, path), text);
  };

  write('a/free.css', '.s-free { transition: opacity 1s; }');
  write('b/gated.css', '@media (prefers-reduced-motion: no-preference) { .s-gated { animation: spin 1s; } }');
  write(
    'c/stilled.css',
    '.s-stilled:hover { transition: transform 1s; }\n@media (prefers-reduced-motion: reduce) { .s-stilled:hover { transition: none; } }',
  );
  write(
    'd/elsewhere.css',
    '.s-moves { transition: transform 1s; }\n@media (prefers-reduced-motion: reduce) { .s-other { transition: none; } }',
  );
  write('e/steps.css', '@keyframes spin { from { transform: none; } to { transform: rotate(1turn); } }');
  write('f/Part.svelte', '<div class="s-part"></div>\n<style>\n  .s-part { animation-name: spin; }\n</style>');
  write('g/off.css', '/* .s-comment { transition: opacity 1s; } */\n.s-off { transition: none; }');
  write(
    'h/early.css',
    '@media (prefers-reduced-motion: reduce) { .s-early { transition: none; } }\n.s-early { transition: color 1s; }',
  );
  write('i/nested.css', '.s-nested { @media (min-width: 800px) { transition: opacity 1s; } }');
  write('j/duration.css', '.s-duration { transition-duration: 1s; }');
  write(
    'k/idiom.css',
    '.s-idiom { transition-duration: 0.3s; }\n@media (prefers-reduced-motion: reduce) { .s-idiom { transition-duration: 0.01ms !important; } }',
  );
}

describe('the scanner, on sheets it writes itself', () => {
  const root = mkdtempSync(join(tmpdir(), 'motion-gate-'));
  afterAll(() => {
    rmSync(root, { recursive: true, force: true });
  });

  writeSheets(root);

  const { examined, ungated } = readUngatedMotion(root, [root]);
  const selectors = ungated.map((motion) => motion.selector);

  it('finds a motion declared outside any gate, in a sheet or a component', () => {
    expect(ungated).toContainEqual({ sheet: 'a/free.css', selector: '.s-free', property: 'transition' });
    expect(ungated).toContainEqual({ sheet: 'f/Part.svelte', selector: '.s-part', property: 'animation-name' });
  });

  it('lets a motion played only on no-preference, or stilled for the same selector on reduce', () => {
    expect(selectors).not.toContain('.s-gated');
    expect(selectors).not.toContain('.s-stilled:hover');
  });

  it('still finds a motion when the reduce block stills a different selector', () => {
    expect(selectors).toContain('.s-moves');
  });

  it('finds a motion stilled only before it, a motion nested in an at-rule, and a lone duration', () => {
    expect(selectors).toContain('.s-early');
    expect(selectors).toContain('.s-nested');
    expect(selectors).toContain('.s-duration');
  });

  it('takes a duration of nothing on reduce as stilling, the common idiom', () => {
    expect(selectors).not.toContain('.s-idiom');
  });

  it('reads neither keyframe steps, nor comments, nor a motion turned off', () => {
    expect(examined).toBe(9);
    expect(selectors).not.toContain('.s-comment');
    expect(selectors).not.toContain('.s-off');
  });
});

describe('the workspace', () => {
  const dirs = [
    ...apps(WORKSPACE).map((app) => app.src),
    join(WORKSPACE, 'packages/veil-ui/src'),
    join(WORKSPACE, 'packages/veil-graph/src'),
  ];
  const { examined, ungated } = readUngatedMotion(WORKSPACE, dirs);

  it('reads motions in every app and the library, so a silent pass cannot mean an empty scan', () => {
    expect(dirs.length).toBeGreaterThan(1);
    expect(examined).toBeGreaterThan(3);
  });

  it('holds every motion still for a reader who asked for reduced motion', () => {
    const reason = 'motions that play under reduced motion — declare them on no-preference, or still them on reduce';
    expect(ungated, reason).toEqual([]);
  });
});

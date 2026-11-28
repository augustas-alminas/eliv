import { readdirSync, readFileSync, statSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { captures, ROOT } from './sources';

/* spec/component-map.md is where the system's description meets its code: a component cannot appear that the
   design system never described, and a described component cannot quietly lose its code. */

const map = readFileSync(resolve(ROOT, '../../../spec/component-map.md'), 'utf8');
const described = new Set(captures(map, /^\| `([a-z-]+)`/gmu));
const built = readdirSync(resolve(ROOT, 'components')).filter((name) =>
  statSync(resolve(ROOT, 'components', name)).isDirectory(),
);

describe('the component map', () => {
  it('describes every component folder', () => {
    expect(built.filter((name) => !described.has(name))).toEqual([]);
  });

  it('has a folder for every component it describes', () => {
    expect([...described].filter((name) => !built.includes(name))).toEqual([]);
  });
});

import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { captures, type Source, sources } from './sources';

/* A custom property that nothing defines resolves to nothing, silently: a typo in a token's name is a missing colour
   that no test would see. Every var(--vl-…) the library reads is defined by veil-tokens or set by the library itself. */

const tokens = readFileSync(resolve(import.meta.dirname, '../../../veil-tokens/src/tokens.css'), 'utf8');
const files = sources(['.css', '.svelte', '.ts']);
const all = files.map(({ text }: Source) => text).join('\n');

const defined = new Set<string>([
  ...captures(tokens, /(--vl-[\w-]+)\s*:/gu),
  ...captures(all, /(--vl-[\w-]+)\s*:/gu),
  ...captures(all, /style:(--vl-[\w-]+)/gu),
  ...captures(all, /setProperty\('(--vl-[\w-]+)'/gu),
]);

describe('every token the library reads exists', () => {
  it('finds tokens to check', () => {
    expect(defined.size).toBeGreaterThan(100);
  });

  it('reads no custom property that nothing defines', () => {
    const missing = files.flatMap(({ path, text }: Source) =>
      captures(text, /var\((--vl-[\w-]+)/gu)
        .filter((name) => !defined.has(name))
        .map((name) => `${path}: ${name}`),
    );
    expect([...new Set(missing)]).toEqual([]);
  });
});

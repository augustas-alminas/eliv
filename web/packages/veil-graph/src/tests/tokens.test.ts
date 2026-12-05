import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { describe, expect, it } from 'vitest';
import { captures, type Source, sources } from './sources';

const tokens = readFileSync(resolve(import.meta.dirname, '../../../veil-tokens/src/tokens.css'), 'utf8');
const files = sources(['.css', '.svelte', '.ts']);
const all = files.map(({ text }: Source) => text).join('\n');

const defined = new Set<string>([
  ...captures(tokens, /(--vl-[\w-]+)\s*:/gu),
  ...captures(all, /(--vl-[\w-]+)\s*:/gu),
  ...captures(all, /style:(--vl-[\w-]+)/gu),
  ...captures(all, /setProperty\('(--vl-[\w-]+)'/gu),
]);

describe('every token veil-graph reads exists', () => {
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

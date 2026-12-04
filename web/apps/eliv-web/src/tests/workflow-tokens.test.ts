import { readdirSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { describe, expect, it } from 'vitest';

const WEB_ROOT = resolve(import.meta.dirname, '../../../..');
const TOKENS_CSS = join(WEB_ROOT, 'packages', 'veil-tokens', 'src', 'tokens.css');
const SRC_ROOT = resolve(import.meta.dirname, '..');

function declaredVeilTokens(): ReadonlySet<string> {
  const css = readFileSync(TOKENS_CSS, 'utf8');
  const set = new Set<string>();
  for (const match of css.matchAll(/(--vl-[a-z0-9-]+)\s*:/gu)) {
    const token = match[1];
    if (token !== undefined) set.add(token);
  }
  return set;
}

function collectFiles(dir: string, exts: readonly string[]): readonly string[] {
  const out: string[] = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, entry.name);
    if (entry.isDirectory()) {
      out.push(...collectFiles(full, exts));
    } else if (exts.some((ext) => entry.name.endsWith(ext))) {
      out.push(full);
    }
  }
  return out;
}

describe('workflows Veil token integrity', () => {
  it('uses only declared --vl-* custom properties across workflows and settings styles', () => {
    const valid = declaredVeilTokens();
    const files = [
      ...collectFiles(join(SRC_ROOT, 'workflows'), ['.css', '.svelte', '.ts']),
      ...collectFiles(join(SRC_ROOT, 'settings'), ['.css']),
      join(SRC_ROOT, 'core', 'workflow-canvas-ports.ts'),
    ];
    const missing: string[] = [];
    for (const file of files) {
      const content = readFileSync(file, 'utf8');
      for (const match of content.matchAll(/var\((--vl-[a-z0-9-]+)\)/gu)) {
        const token = match[1];
        if (token !== undefined && !valid.has(token)) {
          missing.push(`${file}: ${token}`);
        }
      }
    }
    expect(missing).toEqual([]);
  });
});

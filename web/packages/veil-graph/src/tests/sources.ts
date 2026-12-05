import { readdirSync, readFileSync, statSync } from 'node:fs';
import { resolve } from 'node:path';

export const ROOT = resolve(import.meta.dirname, '..');

export interface Source {
  readonly path: string;
  readonly text: string;
}

export function sources(endings: readonly string[], dir = ROOT, prefix = ''): Source[] {
  const found: Source[] = [];
  for (const entry of readdirSync(dir)) {
    const full = `${dir}/${entry}`;
    const rel = prefix === '' ? entry : `${prefix}/${entry}`;
    if (statSync(full).isDirectory()) found.push(...sources(endings, full, rel));
    else if (endings.some((ending) => entry.endsWith(ending))) {
      found.push({ path: rel, text: readFileSync(full, 'utf8') });
    }
  }
  return found;
}

export function ruleBodies(css: string): string {
  return css.replaceAll(/\/\*[\s\S]*?\*\//gu, '').replaceAll(/@(?:media|container)[^{]*\{/gu, '{');
}

export function captures(text: string, pattern: Readonly<RegExp>): string[] {
  const found: string[] = [];
  for (const match of text.matchAll(pattern)) if (match[1] !== undefined) found.push(match[1]);
  return found;
}

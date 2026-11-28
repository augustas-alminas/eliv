import { readdirSync, readFileSync, statSync } from 'node:fs';
import { resolve } from 'node:path';

export const ROOT = resolve(import.meta.dirname, '..');

export interface Source {
  readonly path: string;
  readonly text: string;
}

/** Every file under the package's source with one of the given endings, as paths relative to it. */
export function sources(endings: readonly string[], dir = ROOT, prefix = ''): Source[] {
  const found: Source[] = [];
  for (const entry of readdirSync(dir)) {
    const full = `${dir}/${entry}`;
    const rel = prefix === '' ? entry : `${prefix}/${entry}`;
    if (statSync(full).isDirectory()) found.push(...sources(endings, full, rel));
    else if (endings.some((ending) => entry.endsWith(ending)))
      found.push({ path: rel, text: readFileSync(full, 'utf8') });
  }
  return found;
}

/** A stylesheet's rules without its comments, and without the conditions of its media and container queries: a
 * breakpoint cannot be a var(), so it is the one place a width may be written down. */
export function ruleBodies(css: string): string {
  return css.replaceAll(/\/\*[\s\S]*?\*\//gu, '').replaceAll(/@(?:media|container)[^{]*\{/gu, '{');
}

/** The first group of every match of a pattern, in order. */
export function captures(text: string, pattern: Readonly<RegExp>): string[] {
  const found: string[] = [];
  for (const match of text.matchAll(pattern)) if (match[1] !== undefined) found.push(match[1]);
  return found;
}

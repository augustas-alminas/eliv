import { readFileSync, readdirSync, statSync } from 'node:fs';
import { relative, resolve } from 'node:path';

/**
 * How much logic a `.svelte` file still carries inline.
 *
 * A script legitimately declares props, constructs a control and binds template expressions, so
 * those are not counted — a component with a dozen props is not carrying a dozen lines of logic.
 * What is counted is everything else, which moves to a control (a `.svelte.ts` class) past roughly
 * thirty lines.
 */

const SCRIPT = /<script[^>]*>([\s\S]*?)<\/script>/gu;

/** An import statement, however many lines it is spread across. */
const IMPORT = /^\s*import\b[\s\S]*?;\s*$/gmu;

/** The props destructure, including its type annotation. */
const PROPS = /let \{[\s\S]*?\} = \$props\(\);/gu;

export function inlineLogic(source: string): number {
  let lines = 0;
  for (const script of source.matchAll(SCRIPT)) {
    const body = (script[1] ?? '').replaceAll(IMPORT, '').replaceAll(PROPS, '');
    lines += body.split('\n').filter((line) => meaningful(line.trim())).length;
  }
  return lines;
}

/** Every `.svelte` file under a root, keyed by its path relative to the workspace. */
export function components(workspace: string, roots: readonly string[]): Map<string, number> {
  const found = new Map<string, number>();
  for (const root of roots) {
    const dir = resolve(workspace, root);
    for (const file of svelteFiles(dir)) {
      found.set(relative(workspace, file).replaceAll('\\', '/'), inlineLogic(readFileSync(file, 'utf8')));
    }
  }
  return found;
}

function meaningful(line: string): boolean {
  if (line === '') return false;
  return !line.startsWith('//') && !line.startsWith('/*') && !line.startsWith('*');
}

function svelteFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((entry) => {
    const path = `${dir}/${entry}`;
    if (statSync(path).isDirectory()) return svelteFiles(path);
    return entry.endsWith('.svelte') ? [path] : [];
  });
}

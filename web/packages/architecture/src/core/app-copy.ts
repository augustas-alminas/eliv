/* oxlint-disable prefer-readonly-parameter-types -- regex matches are read, never written */
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { relative, resolve } from 'node:path';

/**
 * The copy a `.svelte` template shows, held to the content rules (spec/foundations/content.md): a label names,
 * supporting text states one fact, help says what to do, an error says what happened and the fix. What breaks it is a
 * line that runs long or explains, the marks of which are its length and its connectors.
 */

/** Past this many words, a line is explaining rather than naming. */
export const LIMIT = 12;

const CONNECTORS =
  /\b(?:so that|because|which means|by itself|rather than|so the|so it|so you|in order to|instead of|whichever)\b|;/iu;

/** The attributes and props whose static values a reader sees or hears. */
const SHOWN = /\b(aria-label|title|placeholder|alt|desc|note|hint|caption|description|missing|label|meta)="([^"{]*)"/gu;

/** Whatever is not shown: scripts, styles, comments. */
const HIDDEN = /<script\b[\s\S]*?<\/script>|<style\b[\s\S]*?<\/style>|<!--[\s\S]*?-->/gu;

/** An HTML entity, whose closing semicolon is not a connector. */
const ENTITY = /&(?:#\d+|#x[\da-f]+|[a-z]+);/giu;

/** A template expression, innermost first, so nested braces fall away one level at a time. */
const EXPRESSION = /\{[^{}]*\}/gu;

/** The lines a template shows: its text between tags, and the static values of the attributes a reader meets. */
export function shownCopy(source: string): string[] {
  const visible = source.replaceAll(HIDDEN, ' ').replaceAll(ENTITY, ' ');
  const lines = [...visible.matchAll(SHOWN)].map((m) => m[2] ?? '');
  let template = visible;
  for (let before = ''; before !== template;) {
    before = template;
    template = template.replaceAll(EXPRESSION, ' ');
  }
  for (const m of template.matchAll(/>([^<>]+)</gu)) lines.push(m[1] ?? '');
  return lines.map((line) => line.replaceAll(/\s+/gu, ' ').trim()).filter((line) => /\p{L}/u.test(line));
}

/** The shown lines that break the standard. */
export function breaches(lines: readonly string[]): string[] {
  return lines.filter((line) => line.split(' ').length > LIMIT || CONNECTORS.test(line));
}

function svelteFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = resolve(dir, name);
    if (statSync(path).isDirectory()) return name === 'node_modules' ? [] : svelteFiles(path);
    return name.endsWith('.svelte') ? [path] : [];
  });
}

/** Every breach under the roots, by file relative to the workspace. */
export function appCopy(workspace: string, roots: readonly string[]): Map<string, string[]> {
  const found = new Map<string, string[]>();
  for (const root of roots) {
    for (const file of svelteFiles(resolve(workspace, root))) {
      const hits = breaches(shownCopy(readFileSync(file, 'utf8')));
      if (hits.length > 0) found.set(relative(workspace, file).replaceAll('\\', '/'), hits);
    }
  }
  return found;
}

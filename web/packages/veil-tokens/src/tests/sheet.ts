import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';

/** The value sheet's blocks, each as its custom properties in source order. */
export interface Sheet {
  readonly light: ReadonlyMap<string, string>;
  readonly darkBySystem: ReadonlyMap<string, string>;
  readonly darkByChoice: ReadonlyMap<string, string>;
  readonly coarse: ReadonlyMap<string, string>;
}

const SOURCE = resolve(import.meta.dirname, '../tokens.css');

/** The body of the first rule whose prelude matches, braces balanced so nested rules stay whole. */
function block(css: string, prelude: Readonly<RegExp>): string {
  const match = prelude.exec(css);
  if (match === null) throw new Error(`tokens.css has no block matching ${prelude.source}`);
  const open = css.indexOf('{', match.index + match[0].length - 1);
  let depth = 0;
  for (let at = open; at < css.length; at += 1) {
    if (css[at] === '{') depth += 1;
    else if (css[at] === '}') {
      depth -= 1;
      if (depth === 0) return css.slice(open + 1, at);
    }
  }
  throw new Error(`tokens.css leaves the block matching ${prelude.source} open`);
}

function properties(body: string): ReadonlyMap<string, string> {
  const found = new Map<string, string>();
  const withoutComments = body.replaceAll(/\/\*[\s\S]*?\*\//gu, '');
  for (const [, name = '', value = ''] of withoutComments.matchAll(/(--vl-[\w-]+)\s*:\s*([^;]+);/gu)) {
    if (found.has(name)) throw new Error(`${name} is declared twice in one block`);
    found.set(name, value.trim());
  }
  return found;
}

export function readSheet(): Sheet {
  const css = readFileSync(SOURCE, 'utf8').replaceAll(/\/\*[\s\S]*?\*\//gu, '');
  const darkMedia = block(css, /@media \(prefers-color-scheme: dark\)\s*\{/u);
  return {
    light: properties(block(css, /^:root\s*\{/mu)),
    darkBySystem: properties(block(darkMedia, /:root:not\(\[data-theme='light'\]\)\s*\{/u)),
    darkByChoice: properties(block(css, /^:root\[data-theme='dark'\]\s*\{/mu)),
    coarse: properties(block(block(css, /@media \(pointer: coarse\)\s*\{/u), /:root\s*\{/u)),
  };
}

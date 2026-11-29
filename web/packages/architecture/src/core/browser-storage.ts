import { readFileSync, readdirSync, statSync } from 'node:fs';
import { relative, resolve } from 'node:path';

/**
 * Finds browser-local persistence APIs (`localStorage`, `sessionStorage`, `indexedDB`,
 * `document.cookie`) in app source code. User preferences and workbench state belong in the Rust
 * daemon so desktop, browser, and native clients share one source of truth.
 */

const FORBIDDEN = /\b(?:localStorage|sessionStorage|indexedDB)\b|\bdocument\.cookie\b/gu;
const COMMENT = /\/\*[\s\S]*?\*\/|\/\/[^\n]*/gu;

export interface BrowserStorageReport {
  readonly examined: number;
  readonly usages: readonly string[];
}

function sourceFiles(dir: string): string[] {
  return readdirSync(dir).flatMap((entry) => {
    const path = `${dir}/${entry}`;
    if (statSync(path).isDirectory()) return sourceFiles(path);
    return /\.(?:ts|svelte)$/u.test(entry) ? [path] : [];
  });
}

export function scanBrowserStorageSource(source: string): readonly string[] {
  const code = source.replaceAll(COMMENT, '');
  const found = new Set<string>();
  for (const match of code.matchAll(FORBIDDEN)) {
    found.add(match[0]);
  }
  return [...found].toSorted();
}

export function readBrowserStorage(srcDir: string): BrowserStorageReport {
  const src = resolve(srcDir);
  const files = sourceFiles(src);
  const usages: string[] = [];
  for (const file of files) {
    const hits = scanBrowserStorageSource(readFileSync(file, 'utf8'));
    if (hits.length > 0) {
      const rel = relative(src, file).replaceAll('\\', '/');
      usages.push(`${rel}: ${hits.join(', ')}`);
    }
  }
  return { examined: files.length, usages: usages.toSorted() };
}

export type TerminalLinkTarget =
  | { readonly kind: 'url'; readonly href: string }
  | { readonly kind: 'file'; readonly path: string; readonly line: number | null };

export interface MatchedTerminalLink {
  readonly start: number;
  readonly end: number;
  readonly text: string;
  readonly target: TerminalLinkTarget;
}

const KNOWN_EXTS = [
  'markdown',
  'svelte',
  'jsonl',
  'jsonc',
  'ndjson',
  'graphql',
  'tsx',
  'jsx',
  'mjs',
  'cjs',
  'mts',
  'cts',
  'html',
  'htm',
  'scss',
  'sass',
  'less',
  'json',
  'toml',
  'yaml',
  'yml',
  'webp',
  'jpeg',
  'avif',
  'bash',
  'diff',
  'patch',
  'lock',
  'conf',
  'ts',
  'js',
  'rs',
  'py',
  'go',
  'md',
  'mdx',
  'css',
  'sql',
  'sh',
  'zsh',
  'ps1',
  'bat',
  'cmd',
  'xml',
  'vue',
  'svg',
  'png',
  'jpg',
  'gif',
  'ico',
  'bmp',
  'txt',
  'log',
  'ini',
  'env',
  'c',
  'h',
  'cc',
  'cpp',
  'hpp',
  'cs',
  'java',
  'kt',
  'rb',
  'php',
  'lua',
].join('|');

const LINE_SUFFIX = '(?::\\d+(?::\\d+)?|\\(\\d+(?:,\\d+)?\\))?';

const TOKEN_RE = new RegExp(
  [
    // Explicit HTTP(S) URLs
    `https?:\\/\\/[^\\s"'<>()\\]\`]+`,
    // Windows absolute paths (e.g. C:\workspace\app\package.json:12)
    `[A-Za-z]:[\\\\/][^\\s"'<>|*?\`]+`,
    // Home-relative paths (e.g. ~/.gemini/antigravity-cli/file.png:12, ~\AppData\file.toml)
    `(?<![\\w@:~\\\\/])~[\\\\/](?:[\\w.@+-]+[\\\\/])*[\\w.@+-]+${LINE_SUFFIX}`,
    // POSIX absolute paths (at least one directory segment)
    `(?<![\\w@:~])\\/(?:[\\w.@+-]+\\/)+[\\w.@+-]+${LINE_SUFFIX}`,
    // Relative paths with forward or backslash directory separators (e.g. docs\architecture.md, ./src/api.ts:42)
    `(?<![\\w@:\\\\/])(?:\\.\\.?[\\\\/]|[\\w.-]+[\\\\/])+[\\w.-]+\\.[A-Za-z0-9]{1,12}(?![A-Za-z0-9_-])${LINE_SUFFIX}`,
    // Bare filenames with known extensions (e.g. package.json, README.md:10)
    `(?<![\\w@:\\\\/])[A-Za-z0-9_.-]+\\.(?:${KNOWN_EXTS})(?![A-Za-z0-9_-])${LINE_SUFFIX}`,
  ].join('|'),
  'giu',
);

function trimTrailingJunk(raw: string): string {
  let end = raw.length;
  while (end > 0) {
    const ch = raw[end - 1];
    if (ch === ',' || ch === ';' || ch === '!' || ch === '?') {
      end -= 1;
      continue;
    }
    if (ch === '.' && !raw.slice(0, end).endsWith('..')) {
      end -= 1;
      continue;
    }
    if (ch === ')' && countChar(raw.slice(0, end), '(') < countChar(raw.slice(0, end), ')')) {
      end -= 1;
      continue;
    }
    if (ch === ']' && countChar(raw.slice(0, end), '[') < countChar(raw.slice(0, end), ']')) {
      end -= 1;
      continue;
    }
    break;
  }
  return raw.slice(0, end);
}

function countChar(text: string, needle: string): number {
  let total = 0;
  for (const ch of text) {
    if (ch === needle) total += 1;
  }
  return total;
}

export function splitFileAndLine(raw: string): { readonly path: string; readonly line: number | null } {
  const normalizedRaw = /^\/[A-Za-z]:[\\/]/u.test(raw) ? raw.slice(1) : raw;
  const paren = /^(.*)\((\d+)(?:,\d+)?\)$/u.exec(normalizedRaw);
  if (paren !== null && paren[1] !== undefined && paren[2] !== undefined) {
    const line = Math.trunc(Number(paren[2]));
    return { path: paren[1], line: line > 0 ? line : null };
  }

  const minColon = /^[A-Za-z]:/u.test(normalizedRaw) ? 2 : 0;
  const lastColon = normalizedRaw.lastIndexOf(':');
  if (lastColon <= minColon) return { path: normalizedRaw, line: null };

  const lastNum = Math.trunc(Number(normalizedRaw.slice(lastColon + 1)));
  if (!/^\d+$/u.test(normalizedRaw.slice(lastColon + 1)) || lastNum <= 0) {
    return { path: normalizedRaw, line: null };
  }

  const beforeLast = normalizedRaw.slice(0, lastColon);
  const prevColon = beforeLast.lastIndexOf(':');
  if (prevColon > minColon && /^\d+$/u.test(beforeLast.slice(prevColon + 1))) {
    const line = Math.trunc(Number(beforeLast.slice(prevColon + 1)));
    if (line > 0) return { path: beforeLast.slice(0, prevColon), line };
  }
  return { path: beforeLast, line: lastNum };
}

/** Finds URLs and local/repo-relative file paths (with optional `:line[:col]`) in a logical line. */
export function findTerminalLinks(text: string): readonly MatchedTerminalLink[] {
  const results: MatchedTerminalLink[] = [];
  TOKEN_RE.lastIndex = 0;
  let match: RegExpExecArray | null = TOKEN_RE.exec(text);
  while (match !== null) {
    const cleaned = trimTrailingJunk(match[0]);
    if (cleaned.length > 0) {
      const start = match.index;
      const end = start + cleaned.length;
      if (/^https?:\/\//iu.test(cleaned)) {
        results.push({ start, end, text: cleaned, target: { kind: 'url', href: cleaned } });
      } else {
        const { path, line } = splitFileAndLine(cleaned);
        if (path.length > 0 && !path.startsWith('//')) {
          results.push({ start, end, text: cleaned, target: { kind: 'file', path, line } });
        }
      }
    }
    match = TOKEN_RE.exec(text);
  }
  return results;
}

/** Parses an OSC 8 hyperlink (`file://...`, `https?://...`, or bare relative/absolute path) into a link target. */
export function parseOsc8Link(uri: string): TerminalLinkTarget | null {
  const trimmed = uri.trim();
  if (trimmed === '') return null;
  if (/^https?:\/\//iu.test(trimmed)) {
    return { kind: 'url', href: trimmed };
  }
  if (/^file:\/\//iu.test(trimmed)) {
    return parseFileUri(trimmed);
  }
  if (!/^[A-Za-z][A-Za-z0-9+.-]{1,}:/u.test(trimmed)) {
    const { path, line } = splitFileAndLine(trimmed);
    return path.length > 0 ? { kind: 'file', path, line } : null;
  }
  return null;
}

function parseFileUri(uri: string): TerminalLinkTarget | null {
  const winTwoSlash = /^file:\/\/([A-Za-z]:[\\/].*)$/iu.exec(uri);
  if (winTwoSlash?.[1] !== undefined) {
    const [rawPath, rawHash] = winTwoSlash[1].split('#');
    const decoded = decodeUriSafe(rawPath ?? '');
    const { path, line } = splitFileAndLine(decoded);
    const resolvedLine = line ?? parseHashLine(rawHash ?? '');
    return path.length > 0 ? { kind: 'file', path, line: resolvedLine } : null;
  }
  try {
    const parsed = new URL(uri);
    let decoded = decodeUriSafe(parsed.pathname);
    if (/^\/[A-Za-z]:/u.test(decoded)) decoded = decoded.slice(1);
    const { path, line } = splitFileAndLine(decoded);
    const resolvedLine = line ?? parseHashLine(parsed.hash.replace(/^#/u, ''));
    return path.length > 0 ? { kind: 'file', path, line: resolvedLine } : null;
  } catch {
    return null;
  }
}

function decodeUriSafe(value: string): string {
  try {
    return decodeURIComponent(value);
  } catch {
    return value;
  }
}

function parseHashLine(hash: string): number | null {
  const match = /^L?(\d+)/u.exec(hash);
  return match?.[1] === undefined ? null : Math.trunc(Number(match[1]));
}

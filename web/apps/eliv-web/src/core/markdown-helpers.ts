import { normalizePathKey } from './store-helpers';

export type FileBadgeTone = 'md' | 'code' | 'data' | 'web' | 'image' | 'doc';

export interface FileBadge {
  readonly label: string;
  readonly tone: FileBadgeTone;
}

const EXT_BADGES: Readonly<Record<string, FileBadge>> = {
  md: { label: 'M↓', tone: 'md' },
  mdx: { label: 'M↓', tone: 'md' },
  html: { label: '<>', tone: 'web' },
  htm: { label: '<>', tone: 'web' },
  json: { label: '{}', tone: 'data' },
  toml: { label: '{}', tone: 'data' },
  yaml: { label: '{}', tone: 'data' },
  yml: { label: '{}', tone: 'data' },
  xml: { label: '<>', tone: 'data' },
  png: { label: 'IMG', tone: 'image' },
  jpg: { label: 'IMG', tone: 'image' },
  jpeg: { label: 'IMG', tone: 'image' },
  gif: { label: 'IMG', tone: 'image' },
  webp: { label: 'IMG', tone: 'image' },
  svg: { label: 'SVG', tone: 'image' },
  ico: { label: 'IMG', tone: 'image' },
  ts: { label: 'TS', tone: 'code' },
  tsx: { label: 'TSX', tone: 'code' },
  mts: { label: 'TS', tone: 'code' },
  cts: { label: 'TS', tone: 'code' },
  js: { label: 'JS', tone: 'code' },
  jsx: { label: 'JSX', tone: 'code' },
  mjs: { label: 'JS', tone: 'code' },
  cjs: { label: 'JS', tone: 'code' },
  rs: { label: 'RS', tone: 'code' },
  py: { label: 'PY', tone: 'code' },
  svelte: { label: 'SV', tone: 'code' },
  vue: { label: 'VUE', tone: 'code' },
  css: { label: 'CSS', tone: 'code' },
  scss: { label: 'CSS', tone: 'code' },
  sh: { label: 'SH', tone: 'code' },
  bash: { label: 'SH', tone: 'code' },
  zsh: { label: 'SH', tone: 'code' },
  ps1: { label: 'PS1', tone: 'code' },
  sql: { label: 'SQL', tone: 'code' },
  go: { label: 'GO', tone: 'code' },
  txt: { label: 'TXT', tone: 'doc' },
  log: { label: 'LOG', tone: 'doc' },
};

const YAML_KEY_LINE = /^[A-Za-z0-9_.-]+\s*:/u;
const FRONTMATTER_CLOSE = /\r?\n---(?:\r?\n|$)/u;

/** Strips a leading YAML frontmatter block (`--- ... ---`) so Markdown renders cleanly without Setext headings. */
export function stripYamlFrontmatter(source: string): string {
  const clean = source.startsWith('\uFEFF') ? source.slice(1) : source;
  const openMatch = /^---[ \t]*\r?\n/u.exec(clean);
  if (openMatch === null) return source;

  const afterOpen = clean.slice(openMatch[0].length);
  if (/^---[ \t]*(?:\r?\n|$)/u.test(afterOpen)) {
    return afterOpen.replace(/^---[ \t]*(?:\r?\n)*/u, '');
  }

  const closeMatch = FRONTMATTER_CLOSE.exec(afterOpen);
  if (closeMatch === null) return source;

  const body = afterOpen.slice(0, closeMatch.index);
  if (!looksLikeYamlFrontmatter(body)) return source;

  const rest = afterOpen.slice(closeMatch.index + closeMatch[0].length);
  return rest.replace(/^(?:\r?\n)+/u, '');
}

function looksLikeYamlFrontmatter(body: string): boolean {
  let sawKey = false;
  for (const rawLine of body.split(/\r?\n/u)) {
    const trimmed = rawLine.trim();
    if (trimmed === '' || trimmed.startsWith('#')) continue;
    if (YAML_KEY_LINE.test(rawLine)) {
      sawKey = true;
      continue;
    }
    if (/^[ \t]+/u.test(rawLine) || /^-[ \t]+/u.test(trimmed)) continue;
    return false;
  }
  return sawKey;
}

export function escapeHtmlAttr(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

function extractExtension(raw: string): string | null {
  let cleaned = raw.trim();
  const hashIdx = cleaned.indexOf('#');
  if (hashIdx !== -1) cleaned = cleaned.slice(0, hashIdx);
  const queryIdx = cleaned.indexOf('?');
  if (queryIdx !== -1) cleaned = cleaned.slice(0, queryIdx);
  cleaned = cleaned.replace(/:\d+(?::\d+)?$/u, '');
  const base = cleaned.replaceAll('\\', '/').split('/').at(-1) ?? '';
  const dot = base.lastIndexOf('.');
  if (dot <= 0 || dot === base.length - 1) return null;
  return base.slice(dot + 1).toLowerCase();
}

/** Returns a compact file-type badge for recognized file extensions, or null for folders/generic targets. */
export function classifyFileBadge(pathOrHref: string): FileBadge | null {
  const ext = extractExtension(pathOrHref);
  if (ext === null) return null;
  return EXT_BADGES[ext] ?? null;
}

/** Renders an external, hash, or local file link with readable styling and an inline file-type badge. */
export function renderMarkdownLink(href: string, innerHtml: string, title?: string | null): string {
  const titleAttr = title === null || title === undefined || title === '' ? '' : ` title="${escapeHtmlAttr(title)}"`;
  if (/^(?:https?:|mailto:)/iu.test(href)) {
    return `<a class="eliv-link-ext" href="${escapeHtmlAttr(href)}" target="_blank" rel="noopener noreferrer"${titleAttr}>${innerHtml}</a>`;
  }
  if (href.startsWith('#')) {
    return `<a class="eliv-link-ext" href="${escapeHtmlAttr(href)}"${titleAttr}>${innerHtml}</a>`;
  }

  const plainLabel = innerHtml.replaceAll(/<[^>]+>/gu, '').trim();
  const badge = classifyFileBadge(href) ?? classifyFileBadge(plainLabel);
  const badgeHtml =
    badge === null
      ? ''
      : `<span class="eliv-file-badge" data-tone="${badge.tone}" aria-hidden="true">${escapeHtmlAttr(badge.label)}</span>`;
  const hoverTitle = title === null || title === undefined || title === '' ? href : title;
  return `<a class="eliv-link-file" href="#" data-eliv-link="${escapeHtmlAttr(href)}" title="${escapeHtmlAttr(hoverTitle)}">${badgeHtml}<span class="eliv-link-text">${innerHtml}</span></a>`;
}

export function wrapMarkdownTable(tableHtml: string): string {
  return `<div class="eliv-md-table-wrap">${tableHtml}</div>`;
}

export function pathBaseName(path: string): string {
  const parts = path.replaceAll('\\', '/').split('/').filter(Boolean);
  return parts.at(-1) ?? path;
}

export function pathParentDir(path: string): string | null {
  const norm = path.replaceAll('\\', '/');
  const idx = norm.lastIndexOf('/');
  if (idx <= 0) return null;
  return norm.slice(0, idx);
}

/**
 * Splits a filesystem or repo path into a shrinkable prefix and a preserved trailing segment (with its separator),
 * so narrow single-line labels keep the final folder or filename readable without RTL reordering quirks.
 */
export function splitDisplayPath(path: string): { readonly head: string; readonly tail: string } {
  const trimmed = path.replace(/[\\/]+$/u, '');
  if (trimmed === '' || /^[A-Za-z]:$/u.test(trimmed)) return { head: '', tail: path };
  const lastSep = Math.max(trimmed.lastIndexOf('/'), trimmed.lastIndexOf('\\'));
  if (lastSep <= 0) return { head: '', tail: trimmed };
  return { head: trimmed.slice(0, lastSep), tail: trimmed.slice(lastSep) };
}

/**
 * A folder shortened to its last `keep` segments (`.claude/skills/lint` → `…/skills/lint`), the part nearest the file
 * that tells siblings apart; a folder that is already short stays whole.
 */
export function trailingDir(dir: string, keep = 2): string {
  const parts = dir.replaceAll('\\', '/').split('/').filter(Boolean);
  return parts.length <= keep ? parts.join('/') : `…/${parts.slice(-keep).join('/')}`;
}

function slashPath(value: string): string {
  return value.replaceAll('\\', '/').replace(/\/+$/u, '');
}

/** A path relative to a project root: `''` for the root itself, the relative path inside it, else `null`. */
export function projectRelativePath(path: string, projectRoot: string): string | null {
  const target = slashPath(path);
  const root = slashPath(projectRoot);
  if (target.toLowerCase() === root.toLowerCase()) return '';
  const prefix = `${root.toLowerCase()}/`;
  return target.toLowerCase().startsWith(prefix) ? target.slice(prefix.length) : null;
}

/** Splits a display path into clean breadcrumb segments. */
export function formatPathBreadcrumb(path: string): readonly string[] {
  return path.replaceAll('\\', '/').split('/').filter(Boolean);
}

/** Returns short tab labels: basename when unique, or `basename · parent` when multiple tabs share a filename. */
export function formatTabLabels(paths: readonly string[]): ReadonlyMap<string, string> {
  const counts = new Map<string, number>();
  for (const path of paths) {
    const baseKey = pathBaseName(path).toLowerCase();
    counts.set(baseKey, (counts.get(baseKey) ?? 0) + 1);
  }

  const labels = new Map<string, string>();
  for (const path of paths) {
    const key = normalizePathKey(path);
    const base = pathBaseName(path);
    if ((counts.get(base.toLowerCase()) ?? 0) > 1) {
      const parent = pathParentDir(path);
      const parentLeaf = parent === null ? null : pathBaseName(parent);
      labels.set(key, parentLeaf === null ? base : `${base} · ${parentLeaf}`);
    } else {
      labels.set(key, base);
    }
  }
  return labels;
}

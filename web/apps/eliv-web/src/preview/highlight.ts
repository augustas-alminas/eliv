import hljs from 'highlight.js/lib/common';

const MAX_HIGHLIGHT_CHARS = 350_000;

export function escapeHtml(raw: string): string {
  return raw
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;')
    .replaceAll("'", '&#39;');
}

function normalizeLanguage(language: string | null | undefined): string | null {
  if (language === undefined || language === null) return null;
  const clean = language.trim().toLowerCase();
  if (clean === '' || clean === 'plaintext' || clean === 'text' || clean === 'txt') return null;
  if (clean === 'tsx' || clean === 'ts') return 'typescript';
  if (clean === 'jsx' || clean === 'js') return 'javascript';
  if (clean === 'svelte' || clean === 'html' || clean === 'vue') return 'xml';
  if (clean === 'toml') return 'ini';
  if (clean === 'sh' || clean === 'zsh') return 'bash';
  if (clean === 'ps1' || clean === 'pwsh') return 'powershell';
  return hljs.getLanguage(clean) === undefined ? null : clean;
}

/** Highlights a code block synchronously into HTML `<span class="hljs-*">` markup. */
export function highlightSnippet(code: string, language?: string | null): string {
  if (code.length > MAX_HIGHLIGHT_CHARS) return escapeHtml(code);
  const lang = normalizeLanguage(language);
  try {
    if (lang !== null) {
      return hljs.highlight(code, { language: lang, ignoreIllegals: true }).value;
    }
    return escapeHtml(code);
  } catch {
    return escapeHtml(code);
  }
}

/**
 * Splits highlight.js HTML across newlines while keeping multi-line `<span>` elements balanced on every line
 * so line-by-line code tables with line numbers and `:line` highlights render cleanly.
 */
export function splitHighlightedLines(html: string): readonly string[] {
  const rawLines = html.split(/\r?\n/u);
  const openTags: string[] = [];
  const out: string[] = [];
  const tagRe = /<\/?span(?:\s+[^>]*)?>/gu;

  for (const line of rawLines) {
    const prefix = openTags.join('');
    tagRe.lastIndex = 0;
    let match = tagRe.exec(line);
    while (match !== null) {
      const tag = match[0];
      if (tag.startsWith('</')) openTags.pop();
      else openTags.push(tag);
      match = tagRe.exec(line);
    }
    const suffix = '</span>'.repeat(openTags.length);
    out.push(`${prefix}${line}${suffix}`);
  }
  return out;
}

/** Highlights full file text and splits into balanced per-line HTML strings. */
export function highlightCodeLines(code: string, language?: string | null): readonly string[] {
  return splitHighlightedLines(highlightSnippet(code, language));
}

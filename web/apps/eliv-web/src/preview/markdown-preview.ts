/* oxlint-disable prefer-readonly-parameter-types -- marked renderer token callbacks */
import DOMPurify from 'dompurify';
import { Marked, Renderer, type Tokens } from 'marked';
import { renderMarkdownLink, stripYamlFrontmatter, wrapMarkdownTable } from '$core';
import { escapeHtml, highlightSnippet } from './highlight';

const baseRenderer = new Renderer();

const md = new Marked({
  gfm: true,
  breaks: false,
  renderer: {
    code(token: Tokens.Code): string {
      const lang = (token.lang ?? '').trim().split(/\s+/u)[0]?.toLowerCase() ?? '';
      if (lang === 'mermaid') {
        const encoded = encodeURIComponent(token.text);
        return `<div class="eliv-pv-mermaid" data-mermaid="${encoded}"><pre class="eliv-pv-md-pre"><code>${escapeHtml(token.text)}</code></pre></div>`;
      }
      const highlighted = highlightSnippet(token.text, lang);
      const langLabel = lang === '' ? '' : `<span class="eliv-pv-code-lang">${escapeHtml(lang)}</span>`;
      return `<div class="eliv-pv-md-code">${langLabel}<pre class="eliv-pv-md-pre"><code class="hljs">${highlighted}</code></pre></div>`;
    },
    link(token: Tokens.Link): string {
      const text = this.parser.parseInline(token.tokens);
      return renderMarkdownLink(token.href, text, token.title);
    },
    table(token: Tokens.Table): string {
      return wrapMarkdownTable(baseRenderer.table.call(this, token));
    },
  },
});

/** Renders GFM Markdown for PreviewPane with YAML frontmatter stripped, syntax highlighting, Mermaid, and safe links. */
export function renderPreviewMarkdown(source: string): string {
  const html = md.parse(stripYamlFrontmatter(source), { async: false });
  return DOMPurify.sanitize(html, {
    ADD_ATTR: ['target', 'rel', 'data-eliv-link', 'data-mermaid', 'data-tone'],
  });
}

function resolveDotRelative(baseFilePath: string, decoded: string): string {
  const normBase = baseFilePath.replaceAll('\\', '/');
  const slashIdx = normBase.lastIndexOf('/');
  const baseDir = slashIdx === -1 ? '' : normBase.slice(0, slashIdx);
  const parts = baseDir === '' ? [] : baseDir.split('/');

  for (const segment of decoded.replaceAll('\\', '/').split('/')) {
    if (segment === '' || segment === '.') continue;
    if (segment === '..') {
      if (parts.length > 1 || (parts.length === 1 && !/^[A-Za-z]:$/u.test(parts[0] ?? ''))) {
        parts.pop();
      }
    } else {
      parts.push(segment);
    }
  }
  return parts.join('/');
}

/** Resolves a Markdown link against the open file's directory, preserving root-relative fallback for the daemon. */
export function resolveRelativeLink(
  baseFilePath: string,
  rawHref: string,
): { readonly path: string; readonly line: number | null; readonly baseFile?: string } | null {
  const trimmed = rawHref.trim();
  if (trimmed === '' || trimmed.startsWith('#')) return null;

  let href = trimmed;
  let line: number | null = null;
  const hashIdx = href.indexOf('#');
  if (hashIdx !== -1) {
    const lineMatch = /^L?(\d+)/u.exec(href.slice(hashIdx + 1));
    if (lineMatch?.[1] !== undefined) line = Math.trunc(Number(lineMatch[1]));
    href = href.slice(0, hashIdx);
  }

  const colonMatch = /^(.*):(\d+)(?::\d+)?$/u.exec(href);
  if (colonMatch?.[1] !== undefined && colonMatch[2] !== undefined && !/^[A-Za-z]$/u.test(colonMatch[1])) {
    href = colonMatch[1];
    line = Math.trunc(Number(colonMatch[2]));
  }
  if (href === '') return null;

  const decoded = decodeSafe(href);
  if (/^\/[A-Za-z]:[\\/]/u.test(decoded)) return { path: decoded.slice(1), line };
  if (/^[A-Za-z]:[\\/]/u.test(decoded) || decoded.startsWith('/')) return { path: decoded, line };
  if (/^\.\.?[\\/]/u.test(decoded)) return { path: resolveDotRelative(baseFilePath, decoded), line };
  return { path: decoded, line, baseFile: baseFilePath };
}

function decodeSafe(input: string): string {
  try {
    return decodeURIComponent(input);
  } catch {
    return input;
  }
}

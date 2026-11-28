/* oxlint-disable typescript/prefer-readonly-parameter-types -- marked renderer token callbacks */
import DOMPurify from 'dompurify';
import { Marked, Renderer, type Tokens } from 'marked';
import { renderMarkdownLink, wrapMarkdownTable } from '$core';

const baseRenderer = new Renderer();

const md = new Marked({
  gfm: true,
  breaks: false,
  renderer: {
    link(token: Tokens.Link): string {
      const text = this.parser.parseInline(token.tokens);
      return renderMarkdownLink(token.href, text, token.title);
    },
    table(token: Tokens.Table): string {
      return wrapMarkdownTable(baseRenderer.table.call(this, token));
    },
  },
});

const CACHE_CAP = 500;
const cache = new Map<string, string>();

/** Memoized Markdown + DOMPurify renderer so large transcripts never re-parse unchanged turns. */
export function renderMarkdown(source: string): string {
  const hit = cache.get(source);
  if (hit !== undefined) return hit;

  const html = md.parse(source, { async: false });
  const safe = DOMPurify.sanitize(html, {
    ADD_ATTR: ['target', 'rel', 'data-eliv-link', 'data-tone'],
  });
  if (cache.size >= CACHE_CAP) {
    const oldest = cache.keys().next().value;
    if (oldest !== undefined) cache.delete(oldest);
  }
  cache.set(source, safe);
  return safe;
}

/* oxlint-disable typescript/prefer-readonly-parameter-types -- marked renderer token callbacks */
import DOMPurify from 'dompurify';
import { Marked, Renderer, type Tokens } from 'marked';
import { escapeHtmlAttr, renderMarkdownLink, replyImage, wrapMarkdownTable } from '$core';

const baseRenderer = new Renderer();

const md = new Marked({
  gfm: true,
  breaks: false,
  renderer: {
    image(token: Tokens.Image): string {
      const image = replyImage(token.href, token.text);
      if (image !== null) {
        const path = escapeHtmlAttr(token.href);
        const label = escapeHtmlAttr(image.label);
        return `<button type="button" class="eliv-tr-image" data-eliv-image="${path}" title="${path}"><span>${label}</span></button>`;
      }
      const label = escapeHtmlAttr(token.text || 'Image');
      return /^https?:\/\//iu.test(token.href) ? renderMarkdownLink(token.href, label, token.title) : label;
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

const CACHE_CAP = 500;
const cache = new Map<string, string>();

/** Memoized Markdown + DOMPurify renderer so large transcripts never re-parse unchanged turns. */
export function renderMarkdown(source: string): string {
  const hit = cache.get(source);
  if (hit !== undefined) return hit;

  const html = md.parse(source, { async: false });
  const safe = DOMPurify.sanitize(html, {
    // Images get a session-scoped URL only after sanitization. Raw HTML cannot supply a source.
    FORBID_TAGS: ['img', 'picture', 'source'],
    ADD_ATTR: ['target', 'rel', 'data-eliv-link', 'data-tone', 'data-eliv-image'],
  });
  if (cache.size >= CACHE_CAP) {
    const oldest = cache.keys().next().value;
    if (oldest !== undefined) cache.delete(oldest);
  }
  cache.set(source, safe);
  return safe;
}

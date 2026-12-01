/* oxlint-disable typescript/prefer-readonly-parameter-types -- marked renderer token callbacks */
import DOMPurify from 'dompurify';
import { Marked, Renderer, type Tokens } from 'marked';
import { escapeHtmlAttr, wrapMarkdownTable } from './markdown-helpers';
import { extractReleaseHighlights } from './update-helpers';

const baseRenderer = new Renderer();
const releaseMd = new Marked({
  gfm: true,
  breaks: false,
  renderer: {
    link(token: Tokens.Link): string {
      const inner = this.parser.parseInline(token.tokens);
      const href = token.href.trim();
      if (!/^(?:https?:|mailto:)/iu.test(href)) return inner;
      const titleAttr =
        token.title === null || token.title === undefined || token.title === ''
          ? ''
          : ` title="${escapeHtmlAttr(token.title)}"`;
      return `<a class="eliv-link-ext" href="${escapeHtmlAttr(href)}" target="_blank" rel="noopener noreferrer"${titleAttr}>${inner}</a>`;
    },
    table(token: Tokens.Table): string {
      return wrapMarkdownTable(baseRenderer.table.call(this, token));
    },
  },
});

/** Renders sanitized HTML for release notes suitable for `.eliv-prose`. */
export function renderReleaseNotesHtml(raw: string | null): string {
  if (raw === null) return '';
  const highlights = extractReleaseHighlights(raw);
  if (highlights === '') return '';
  const html = releaseMd.parse(highlights, { async: false });
  return DOMPurify.sanitize(html, { ADD_ATTR: ['target', 'rel'] });
}

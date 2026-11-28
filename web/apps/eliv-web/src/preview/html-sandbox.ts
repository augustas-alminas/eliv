/* oxlint-disable prefer-readonly-parameter-types -- reads browser CSSStyleDeclaration */

function readToken(styles: CSSStyleDeclaration, name: string, fallback: string): string {
  const val = styles.getPropertyValue(name).trim();
  return val === '' ? fallback : val;
}

function isDarkMode(): boolean {
  const attr = document.documentElement.dataset['theme'];
  if (attr === 'dark') return true;
  if (attr === 'light') return false;
  return globalThis.matchMedia('(prefers-color-scheme: dark)').matches;
}

function themeBridgeStyle(): string {
  const styles = globalThis.getComputedStyle(document.documentElement);
  const scheme = isDarkMode() ? 'dark' : 'light';
  const entries: readonly (readonly [string, string])[] = [
    ['--vl-ground', readToken(styles, '--vl-ground', '#141317')],
    ['--vl-surface', readToken(styles, '--vl-surface', '#1b1a20')],
    ['--vl-sunken', readToken(styles, '--vl-sunken', '#100f13')],
    ['--vl-ink', readToken(styles, '--vl-ink', '#eceaf4')],
    ['--vl-ink-2', readToken(styles, '--vl-ink-2', '#b8b4c4')],
    ['--vl-ink-3', readToken(styles, '--vl-ink-3', '#8a8696')],
    ['--vl-line', readToken(styles, '--vl-line', '#2d2b35')],
    ['--vl-accent-ink', readToken(styles, '--vl-accent-ink', '#c7b5f0')],
    ['--vl-accent-fill', readToken(styles, '--vl-accent-fill', '#d6c9f0')],
    ['--vl-font-sans', readToken(styles, '--vl-font-sans', 'system-ui, sans-serif')],
    ['--vl-font-mono', readToken(styles, '--vl-font-mono', 'ui-monospace, monospace')],
  ];
  const vars = entries.map(([k, v]) => `${k}:${v};`).join('');

  return `<style data-eliv-bridge>:root{color-scheme:${scheme};${vars}}:where(html,body){background:var(--vl-ground);color:var(--vl-ink);font-family:var(--vl-font-sans);}</style>`;
}

/** What the preview posts to ELIV the first time the reader clicks, scrolls or types in it. */
export const PREVIEW_INTERACT_MESSAGE = 'eliv:preview-interact';

/**
 * The parent page never sees pointer, wheel or key events inside the iframe, so the preview reports the first one
 * itself (once per load) and a transient tab can be kept open. A constant string, posted only to the parent.
 */
const INTERACTION_BRIDGE = `<script data-eliv-bridge>(()=>{let sent=false;const ping=()=>{if(sent)return;sent=true;parent.postMessage('${PREVIEW_INTERACT_MESSAGE}','*');};for(const type of ['pointerdown','wheel','keydown'])addEventListener(type,ping,{capture:true,passive:true});})();</script>`;

/**
 * Injects ELIV's current theme tokens into HTML rendered inside `<iframe sandbox="allow-scripts">`
 * (never `allow-same-origin`) so standalone previews match dark/light mode with zero-specificity defaults, plus
 * the interaction bridge above.
 */
export function buildSandboxedHtml(source: string): string {
  const bridge = `${themeBridgeStyle()}${INTERACTION_BRIDGE}`;
  const headMatch = /<head(?:\s[^>]*)?>/iu.exec(source);
  if (headMatch !== null) {
    const idx = headMatch.index + headMatch[0].length;
    return `${source.slice(0, idx)}${bridge}${source.slice(idx)}`;
  }
  const htmlMatch = /<html(?:\s[^>]*)?>/iu.exec(source);
  if (htmlMatch !== null) {
    const idx = htmlMatch.index + htmlMatch[0].length;
    return `${source.slice(0, idx)}<head>${bridge}</head>${source.slice(idx)}`;
  }
  return `<!doctype html><html><head><meta charset="utf-8">${bridge}</head><body>${source}</body></html>`;
}

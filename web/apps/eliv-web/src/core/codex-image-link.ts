import type { TerminalLinkTarget } from './link-parser';

// Codex can prefix this label with a bullet or with a collapsed tool group's count.
// Accept only a complete local image path. Never guess the target of a clipped label.
const VIEWED_IMAGE =
  /(?:^|[·•└]\s*)(Viewed image\s+((?:[a-z]:[\\/]|\/(?!\/))[^…\r\n|]+?\.(?:png|jpe?g|webp|gif|bmp|ico|avif)))\s*$/iu;

/** The offset and text come from the same xterm row, so wide cells count correctly. */
export function codexImageLinkAt(text: string, offset: number): TerminalLinkTarget | null {
  const match = VIEWED_IMAGE.exec(text);
  const label = match?.[1];
  const path = match?.[2];
  if (match === null || label === undefined || path === undefined || path.includes('...')) return null;
  const start = match.index + match[0].indexOf(label);
  if (offset < start || offset >= start + label.length) return null;
  return { kind: 'file', path, line: null };
}

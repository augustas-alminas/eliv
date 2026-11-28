/* oxlint-disable typescript/prefer-readonly-parameter-types -- xterm.js ILinkProvider uses mutable DOM & buffer interfaces */
import type { IBufferLine, IBufferRange, ILink, ILinkProvider, Terminal } from '@xterm/xterm';
import { findTerminalLinks, type TerminalLinkTarget } from '$core';

/**
 * Plain left-click opens links when the CLI is not capturing mouse events (`mouseTrackingMode === 'none'`) and
 * the user didn't drag-select text. Ctrl/Cmd+Click always opens links, even inside mouse-tracking TUIs like Pi.
 */
export function shouldActivateTerminalLink(terminal: Terminal, event: MouseEvent): boolean {
  if (event.button !== 0) return false;
  if (event.ctrlKey || event.metaKey) return true;
  return !terminal.hasSelection() && terminal.modes.mouseTrackingMode === 'none';
}

interface LogicalLine {
  readonly text: string;
  readonly rowStarts: readonly number[];
  readonly firstRow: number;
}

function collectLogicalLine(terminal: Terminal, row1Based: number): LogicalLine | null {
  const buf = terminal.buffer.active;
  let first = row1Based - 1;
  while (first > 0) {
    const line: IBufferLine | undefined = buf.getLine(first);
    if (line === undefined || !line.isWrapped) break;
    first -= 1;
  }

  let last = row1Based - 1;
  while (last + 1 < buf.length) {
    const next: IBufferLine | undefined = buf.getLine(last + 1);
    if (next === undefined || !next.isWrapped) break;
    last += 1;
  }

  const rowStarts: number[] = [];
  let text = '';
  for (let row = first; row <= last; row += 1) {
    const line = buf.getLine(row);
    if (line === undefined) return null;
    rowStarts.push(text.length);
    text += line.translateToString(row === last);
  }
  return { text, rowStarts, firstRow: first + 1 };
}

function offsetToCell(logical: LogicalLine, offset: number): { readonly x: number; readonly y: number } {
  const { rowStarts, firstRow } = logical;
  let idx = rowStarts.length - 1;
  for (let i = 0; i < rowStarts.length; i += 1) {
    const nextStart = rowStarts[i + 1];
    if (nextStart === undefined || offset < nextStart) {
      idx = i;
      break;
    }
  }
  const rowStart = rowStarts[idx] ?? 0;
  return { x: offset - rowStart + 1, y: firstRow + idx };
}

function toBufferRange(logical: LogicalLine, start: number, end: number): IBufferRange {
  const s = offsetToCell(logical, start);
  const e = offsetToCell(logical, Math.max(start, end - 1));
  return { start: { x: s.x, y: s.y }, end: { x: e.x, y: e.y } };
}

/** Creates an xterm.js link provider that joins soft-wrapped rows and activates cleanly on click or Ctrl/Cmd+Click. */
export function createTerminalLinkProvider(
  terminal: Terminal,
  onActivate: (target: TerminalLinkTarget) => void,
): ILinkProvider {
  return {
    provideLinks(bufferLineNumber: number, callback: (links: ILink[] | undefined) => void): void {
      const logical = collectLogicalLine(terminal, bufferLineNumber);
      if (logical === null || logical.text.trim() === '') {
        callback([]);
        return;
      }

      const links: ILink[] = [];
      for (const match of findTerminalLinks(logical.text)) {
        const range = toBufferRange(logical, match.start, match.end);
        if (bufferLineNumber < range.start.y || bufferLineNumber > range.end.y) continue;
        links.push({
          range,
          text: match.text,
          decorations: { pointerCursor: true, underline: true },
          activate(event: MouseEvent): void {
            if (!shouldActivateTerminalLink(terminal, event)) return;
            onActivate(match.target);
          },
        });
      }
      callback(links);
    },
  };
}

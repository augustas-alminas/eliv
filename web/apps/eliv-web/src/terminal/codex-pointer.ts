/* oxlint-disable prefer-readonly-parameter-types -- xterm and DOM mouse events */
import type { Terminal } from '@xterm/xterm';
import { codexImageLinkAt, type TerminalLinkTarget } from '$core';
import { mouseCellCoords } from './terminal-helpers';

function imageAt(terminal: Terminal, event: MouseEvent): TerminalLinkTarget | null {
  const buf = terminal.buffer.active;
  if (buf.type !== 'alternate' || terminal.modes.mouseTrackingMode === 'none') return null;
  const { col, row } = mouseCellCoords(terminal, event);
  const line = buf.getLine(buf.viewportY + row - 1);
  if (line === undefined) return null;
  return codexImageLinkAt(line.translateToString(true), line.translateToString(false, 0, col - 1).length);
}

// In fullscreen mode Codex opens viewed images on mouse release. Own both halves of
// that gesture before xterm can forward them, leaving other clicks and wheel input alone.
export function attachCodexPointer(terminal: Terminal, open: (target: TerminalLinkTarget) => void): () => void {
  const element = terminal.element;
  let press: { readonly x: number; readonly y: number; readonly path: string } | undefined;
  const down = (event: MouseEvent): void => {
    press = undefined;
    if (event.button !== 0 || event.shiftKey || event.altKey || terminal.hasSelection()) return;
    const target = imageAt(terminal, event);
    if (target?.kind !== 'file') return;
    press = { x: event.clientX, y: event.clientY, path: target.path };
    event.stopImmediatePropagation();
    event.preventDefault();
    terminal.focus();
  };
  const up = (event: MouseEvent): void => {
    if (press === undefined || event.button !== 0) return;
    const start = press;
    press = undefined;
    event.stopImmediatePropagation();
    event.preventDefault();
    if (Math.hypot(event.clientX - start.x, event.clientY - start.y) > 4) return;
    const target = imageAt(terminal, event);
    if (target?.kind === 'file' && target.path === start.path) open(target);
  };
  element?.addEventListener('mousedown', down, true);
  element?.addEventListener('mouseup', up, true);
  return () => {
    element?.removeEventListener('mousedown', down, true);
    element?.removeEventListener('mouseup', up, true);
  };
}

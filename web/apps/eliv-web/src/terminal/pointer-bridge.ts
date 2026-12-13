/* oxlint-disable prefer-readonly-parameter-types -- xterm and its live WebSocket */
import type { Terminal } from '@xterm/xterm';
import type { HarnessKind, TerminalLinkTarget } from '$core';
import { attachCodexPointer } from './codex-pointer';
import { attachAltWheelBridge } from './terminal-helpers';

export function attachTerminalPointerBridge(
  harness: HarnessKind,
  terminal: Terminal,
  ws: WebSocket,
  encoder: TextEncoder,
  openFile?: (target: TerminalLinkTarget) => void,
): (() => void) | undefined {
  if (harness === 'codex' && openFile !== undefined) return attachCodexPointer(terminal, openFile);
  if (harness === 'pi') attachAltWheelBridge(terminal, ws, encoder);
  return undefined;
}

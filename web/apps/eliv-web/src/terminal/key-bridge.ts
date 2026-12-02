/* oxlint-disable prefer-readonly-parameter-types -- binds xterm.js DOM keyboard handler to binary WebSocket */
import type { Terminal } from '@xterm/xterm';
import { resolveTerminalKeyOverride, type HarnessKind } from '$core';

export function attachTerminalKeyBridge(
  terminal: Terminal,
  ws: WebSocket,
  encoder: TextEncoder,
  harness: HarnessKind,
  dialogKeys = false,
): void {
  terminal.attachCustomKeyEventHandler((event) => {
    if (dialogKeys && !event.isComposing && (event.key === 'Escape' || event.key === 'Tab')) {
      return false;
    }
    const decision = resolveTerminalKeyOverride(event, harness);
    if (decision.action === 'pass') return true;
    if (decision.action === 'bubble') return false;
    event.preventDefault();
    if (decision.action === 'send' && ws.readyState === WebSocket.OPEN) {
      ws.send(encoder.encode(decision.data));
    }
    return false;
  });
}

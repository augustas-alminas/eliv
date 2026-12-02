/* oxlint-disable prefer-readonly-parameter-types -- reads xterm.js Terminal dimensions and DOM WheelEvent */
import type { Terminal } from '@xterm/xterm';
import type { PtyServerControl, TerminalPrefs } from '$core';
import { buildOscColorReply, readTerminalTheme } from './theme';

export function parsePtyControl(raw: string): PtyServerControl | null {
  try {
    const parsed: unknown = JSON.parse(raw);
    if (typeof parsed !== 'object' || parsed === null || !('type' in parsed)) return null;
    if (parsed.type === 'replay_start' && 'cols' in parsed && 'rows' in parsed) {
      const truncated = 'truncated' in parsed && parsed.truncated === true;
      return { type: 'replay_start', cols: Number(parsed.cols), rows: Number(parsed.rows), truncated };
    }
    if (parsed.type === 'replay_end') return { type: 'replay_end' };
    if (parsed.type === 'closed' && 'reason' in parsed) {
      return { type: 'closed', reason: String(parsed.reason) };
    }
  } catch {
    // Ignore non-JSON frame.
  }
  return null;
}

export function wheelCellCoords(terminal: Terminal, event: WheelEvent): { readonly col: number; readonly row: number } {
  const screen = terminal.element?.querySelector<HTMLElement>('.xterm-screen');
  if (screen === null || screen === undefined) {
    return { col: Math.max(1, Math.ceil(terminal.cols / 2)), row: Math.max(1, Math.ceil(terminal.rows / 2)) };
  }
  const rect = screen.getBoundingClientRect();
  const col = rect.width > 0 ? Math.floor(((event.clientX - rect.left) / rect.width) * terminal.cols) + 1 : 1;
  const row = rect.height > 0 ? Math.floor(((event.clientY - rect.top) / rect.height) * terminal.rows) + 1 : 1;
  return {
    col: Math.min(terminal.cols, Math.max(1, col)),
    row: Math.min(terminal.rows, Math.max(1, row)),
  };
}

// Long enough for the program to see the shorter size as its own resize event. Sent back to back, the two sizes
// cancel out before it looks (measured with Node on ConPTY: no resize event, nothing repainted).
const REPAINT_NUDGE_MS = 80;

/**
 * A replay cut short by the daemon's scrollback ring restores a full-screen program's modes but redraws only
 * what the program painted last; one that repaints by diff leaves the rest of the screen blank. Making the PTY
 * one row shorter and then restoring it makes the program paint the whole screen again. The local terminal
 * keeps its size, so nothing reflows; the size sent back is read when the timer fires, so a real resize in
 * between wins.
 */
export function requestFullRepaint(terminal: Terminal, ws: WebSocket): void {
  if (terminal.buffer.active.type !== 'alternate' || terminal.rows < 3 || ws.readyState !== WebSocket.OPEN) return;
  ws.send(JSON.stringify({ type: 'resize', cols: terminal.cols, rows: terminal.rows - 1 }));
  setTimeout(() => {
    if (ws.readyState !== WebSocket.OPEN) return;
    ws.send(JSON.stringify({ type: 'resize', cols: terminal.cols, rows: terminal.rows }));
  }, REPAINT_NUDGE_MS);
}

export function prefsKey(prefs: TerminalPrefs): string {
  return `${prefs.fontFamily}|${String(prefs.fontSize)}|${String(prefs.lineHeight)}|${prefs.renderer}`;
}

/** Settles once the regular and bold faces of the terminal font have loaded or failed to. */
export async function loadTerminalFonts(prefs: TerminalPrefs): Promise<void> {
  const size = String(prefs.fontSize);
  await Promise.allSettled([
    document.fonts.load(`400 ${size}px "${prefs.fontFamily}"`),
    document.fonts.load(`600 ${size}px "${prefs.fontFamily}"`),
    document.fonts.ready,
  ]);
}

export function isAtBottom(terminal: Terminal): boolean {
  const buf = terminal.buffer.active;
  return buf.viewportY >= buf.baseY;
}

/**
 * Pi emits SGR mouse-mode DECSET (?1000h..?1006h) before enabling ENABLE_VIRTUAL_TERMINAL_INPUT on Windows, so
 * ConPTY drops the outbound mode switch while keeping alt-screen (?1049h) and forwarding inbound SGR wheel codes.
 * Bridge wheel ticks to SGR mouse wheel (\x1b[<64/65;col;rowM) so wheel scrolls Pi instead of sending Up/Down arrows.
 */
export function attachAltWheelBridge(terminal: Terminal, ws: WebSocket, encoder: TextEncoder): void {
  let accum = 0;

  const wheelTicks = (event: WheelEvent): number => {
    if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) return event.deltaY < 0 ? -1 : 1;
    if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) return event.deltaY < 0 ? -3 : 3;
    if ((accum > 0 && event.deltaY < 0) || (accum < 0 && event.deltaY > 0)) accum = 0;
    if (Math.abs(event.deltaY) >= 80) {
      accum = 0;
      return event.deltaY < 0 ? -1 : 1;
    }
    accum += event.deltaY;
    const ticks = Math.trunc(accum / 40);
    if (ticks !== 0) accum -= ticks * 40;
    return ticks;
  };

  terminal.attachCustomWheelEventHandler((event) => {
    if (terminal.buffer.active.type !== 'alternate' || terminal.modes.mouseTrackingMode !== 'none') {
      return true;
    }
    if (event.deltaY === 0 || ws.readyState !== WebSocket.OPEN) return false;
    const ticks = wheelTicks(event);
    if (ticks === 0) {
      event.preventDefault();
      return false;
    }
    const { col, row } = wheelCellCoords(terminal, event);
    const base = ticks < 0 ? 64 : 65;
    const mod = (event.shiftKey ? 4 : 0) | (event.altKey ? 8 : 0) | (event.ctrlKey ? 16 : 0);
    const seq = `\u001B[<${String(base | mod)};${String(col)};${String(row)}M`.repeat(Math.min(5, Math.abs(ticks)));
    ws.send(encoder.encode(seq));
    event.preventDefault();
    return false;
  });
}

/**
 * WORKAROUND(@xterm/xterm 5.5 + agy): keeps a terminal that followed the bottom there for a short window after a
 * resize was sent to the program.
 *
 * On resize, agy waits ~135ms, emits ESC[2J ESC[3J (clearing scrollback), then re-prints its history. When the
 * ESC[3J reaches xterm.js before the repaint, 5.5's `Viewport._innerRefresh()` shrinks the scroll area first, the
 * browser clamps scrollTop to 0 and queues a DOM `scroll` event, and `_handleScroll` later turns that event into
 * `scrollLines(-N, suppressScrollEvent = true)`: the view jumps to line 0 and stops following output, without
 * `terminal.onScroll` firing. Hence the DOM `scroll` listener next to onScroll / onWriteParsed.
 *
 * The window ends at once on anything the user does to scroll or select (wheel, touch, any pointer press, a
 * scrollback key), so it never fights a deliberate scroll. Outside the window nothing here acts.
 * Remove once @xterm/xterm 6+ guards the refresh or agy stops emitting ESC[3J on resize.
 */
export function attachResizeScrollPin(
  container: HTMLElement,
  terminal: Terminal,
  isPinWindowActive: () => boolean,
  onUserScrollIntent: () => void,
): () => void {
  const viewport = container.querySelector<HTMLElement>('.xterm-viewport');
  const keepBottom = (): void => {
    if (!isPinWindowActive() || terminal.buffer.active.type !== 'normal') return;
    if (terminal.buffer.active.viewportY < terminal.buffer.active.baseY) terminal.scrollToBottom();
  };
  const onKeyDown = (event: KeyboardEvent): void => {
    if (event.key === 'PageUp' || event.key === 'Home') onUserScrollIntent();
  };
  const opts = { passive: true, capture: true } as const;
  container.addEventListener('wheel', onUserScrollIntent, opts);
  container.addEventListener('touchstart', onUserScrollIntent, opts);
  container.addEventListener('pointerdown', onUserScrollIntent, opts);
  container.addEventListener('keydown', onKeyDown, opts);
  viewport?.addEventListener('scroll', keepBottom, { passive: true });
  const scrollSub = terminal.onScroll(keepBottom);
  const parsedSub = terminal.onWriteParsed(keepBottom);

  return () => {
    container.removeEventListener('wheel', onUserScrollIntent, true);
    container.removeEventListener('touchstart', onUserScrollIntent, true);
    container.removeEventListener('pointerdown', onUserScrollIntent, true);
    container.removeEventListener('keydown', onKeyDown, true);
    viewport?.removeEventListener('scroll', keepBottom);
    scrollSub.dispose();
    parsedSub.dispose();
  };
}

/**
 * Answers OSC 10/11/4 terminal color queries on pass-through PTYs (macOS/Linux) so CLIs derive rich themes.
 * Windows system ConPTY (conhost.exe) swallows OSC 10/11 and answers DA1 immediately while still forwarding
 * OSC 4;0..15;?, so only answer OSC 4 when OSC 10 or 11 was actually observed to avoid sending unsolicited
 * replies into stdin after the CLI already closed its query.
 */
export function registerOscColorQueries(
  terminal: Terminal,
  ws: WebSocket,
  encoder: TextEncoder,
  isReplaying: () => boolean,
): readonly { dispose(): void }[] {
  let sawOsc10Or11 = false;
  const codes: readonly (4 | 10 | 11)[] = [10, 11, 4];
  return codes.map((code) =>
    terminal.parser.registerOscHandler(code, (data) => {
      if (isReplaying() || ws.readyState !== WebSocket.OPEN) return false;
      if (code === 10 || code === 11) {
        if (data.trim() === '?') sawOsc10Or11 = true;
      } else if (!sawOsc10Or11) {
        return false;
      }
      const reply = buildOscColorReply(code, data);
      if (reply === null) return false;
      ws.send(encoder.encode(reply));
      return true;
    }),
  );
}

export function observeTerminalTheme(terminal: Terminal): MutationObserver {
  const observer = new MutationObserver(() => {
    terminal.options.theme = readTerminalTheme();
    terminal.clearTextureAtlas();
  });
  observer.observe(document.documentElement, {
    attributes: true,
    attributeFilter: ['data-theme', 'data-register'],
  });
  return observer;
}

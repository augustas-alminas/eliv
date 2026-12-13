/* oxlint-disable prefer-readonly-parameter-types -- manages warm xterm.js instance and binary WebSocket lifecycle */
import { FitAddon } from '@xterm/addon-fit';
import { Unicode11Addon } from '@xterm/addon-unicode11';
import { WebglAddon } from '@xterm/addon-webgl';
import { Terminal } from '@xterm/xterm';
import {
  parseOsc8Link,
  SyncOutputBuffer,
  terminalFontStack,
  type ApiClient,
  type HarnessKind,
  type TerminalLinkTarget,
  type TerminalPrefs,
} from '$core';
import { attachTerminalKeyBridge } from './key-bridge';
import { createTerminalLinkProvider, shouldActivateTerminalLink } from './link-provider';
import { attachTerminalPointerBridge } from './pointer-bridge';
import {
  attachResizeScrollPin,
  isAtBottom,
  loadTerminalFonts,
  observeTerminalTheme,
  parsePtyControl,
  prefsKey,
  registerOscColorQueries,
  requestFullRepaint,
} from './terminal-helpers';
import { readTerminalTheme } from './theme';

// WORKAROUND(@xterm/xterm 5.5 + agy): covers agy's ~240ms resize-remount cadence with margin; see
// attachResizeScrollPin in terminal-helpers.ts for the full upstream race and removal conditions.
const RESIZE_SCROLL_PIN_WINDOW_MS = 650;
// A size change fits at once; while more changes keep arriving (a window drag) one last fit follows this long
// after the final one, so a drag costs two PTY resizes instead of one per frame.
const RESIZE_SETTLE_MS = 100;

export class TerminalControl {
  #terminal: Terminal | null = null;
  #fit: FitAddon | null = null;
  #webgl: WebglAddon | null = null;
  #ws: WebSocket | null = null;
  #container: HTMLElement | null = null;
  #resizeObserver: ResizeObserver | null = null;
  #themeObserver: MutationObserver | null = null;
  #onVisibilityChange: (() => void) | null = null;
  #resizeTimer: ReturnType<typeof setTimeout> | null = null;
  #syncBuffer: SyncOutputBuffer | null = null;
  #disposed = false;
  #active = true;
  #ephemeral = false;
  #resizing = false;
  #pendingResize = false;
  /** Whether the view followed the bottom when the current run of size changes began; null between runs. */
  #followedBottom: boolean | null = null;
  #pinThroughResizeUntil = 0;
  #pinnedToBottom = true;
  #replaying = false;
  #replay = { cols: 0, rows: 0, truncated: false };
  #lastCols = 0;
  #lastRows = 0;
  #lastPrefsKey = '';
  readonly #encoder = new TextEncoder();

  mount(
    container: HTMLElement,
    api: ApiClient,
    sessionId: string,
    prefs: TerminalPrefs,
    harness: HarnessKind = 'shell',
    onOpenLink?: (target: TerminalLinkTarget) => void,
    ephemeral = false,
  ): () => void {
    this.#resetMountState(container, prefs, ephemeral);
    const handleLink = (target: TerminalLinkTarget): void => {
      if (target.kind === 'url') globalThis.open(target.href, '_blank', 'noopener,noreferrer');
      else onOpenLink?.(target);
    };
    const { terminal, fit } = this.#createTerminal(container, prefs, handleLink);
    const linkSub = terminal.registerLinkProvider(createTerminalLinkProvider(terminal, handleLink));
    const { ws } = this.#connectSocket(api.wsPtyUrl(sessionId), terminal);
    const oscSubs = registerOscColorQueries(terminal, ws, this.#encoder, () => this.#replaying);
    const dataSub = terminal.onData((text) => {
      if (ws.readyState === WebSocket.OPEN) ws.send(this.#encoder.encode(text));
    });
    attachTerminalKeyBridge(terminal, ws, this.#encoder, harness, ephemeral);
    const disposePointer = attachTerminalPointerBridge(harness, terminal, ws, this.#encoder, onOpenLink);
    const disposePin = attachResizeScrollPin(
      container,
      terminal,
      () => !this.#disposed && this.#active && Date.now() < this.#pinThroughResizeUntil,
      () => {
        this.#pinThroughResizeUntil = 0;
      },
    );
    this.#syncFonts(terminal, prefs);
    this.#observeResize(container);
    this.#themeObserver = observeTerminalTheme(terminal);
    this.#observeVisibility(terminal);
    return () => {
      disposePointer?.();
      disposePin();
      for (const sub of oscSubs) sub.dispose();
      linkSub.dispose();
      dataSub.dispose();
      fit.dispose();
      this.dispose();
    };
  }

  #resetMountState(container: HTMLElement, prefs: TerminalPrefs, ephemeral: boolean): void {
    this.dispose();
    this.#disposed = false;
    this.#active = true;
    this.#ephemeral = ephemeral;
    this.#resizing = false;
    this.#pendingResize = false;
    this.#followedBottom = null;
    this.#pinThroughResizeUntil = 0;
    this.#pinnedToBottom = true;
    this.#container = container;
    this.#replay = { cols: 0, rows: 0, truncated: false };
    this.#lastCols = 0;
    this.#lastRows = 0;
    this.#lastPrefsKey = prefsKey(prefs);
  }

  applyPrefs(prefs: TerminalPrefs): void {
    const terminal = this.#terminal;
    if (terminal === null) return;
    const key = prefsKey(prefs);
    if (key === this.#lastPrefsKey) return;
    this.#lastPrefsKey = key;
    terminal.options.fontFamily = terminalFontStack(prefs.fontFamily);
    terminal.options.fontSize = prefs.fontSize;
    terminal.options.lineHeight = prefs.lineHeight;
    this.#syncRenderer(terminal, prefs.renderer);
    this.#syncFonts(terminal, prefs);
  }

  setActive(active: boolean): void {
    const wasActive = this.#active;
    this.#active = active;
    const terminal = this.#terminal;
    if (terminal === null) return;
    if (!active) {
      if (wasActive) this.#pinnedToBottom = isAtBottom(terminal);
      return;
    }
    this.#repaintAndFocus(terminal, !this.#ephemeral);
  }

  /** xterm.js cannot take focus while its slot is unpainted, so the slot focuses it again once it is shown. */
  focus(): void {
    this.#terminal?.focus();
  }

  /** Pastes text into the live terminal, respecting bracketed paste mode when enabled by the running CLI. */
  paste(text: string): boolean {
    if (this.#disposed || this.#terminal === null || this.#ws?.readyState !== WebSocket.OPEN || text.length === 0) {
      return false;
    }
    this.#terminal.paste(text);
    return true;
  }

  /** Runs `listener` after each frame xterm.js draws, until the returned function is called. */
  onRender(listener: () => void): () => void {
    const sub = this.#terminal?.onRender(listener);
    return () => sub?.dispose();
  }

  setResizing(resizing: boolean): void {
    const wasResizing = this.#resizing;
    this.#resizing = resizing;
    if (resizing) {
      // A fit still owed for an earlier size change is carried over to the release.
      if (this.#resizeTimer !== null) {
        clearTimeout(this.#resizeTimer);
        this.#resizeTimer = null;
        this.#pendingResize = true;
      }
      return;
    }
    if (!wasResizing) return;
    if (this.#pendingResize && this.#active) this.#fitAndSend();
    this.#pendingResize = false;
    this.#followedBottom = null;
  }

  dispose(): void {
    this.#disposed = true;
    if (this.#resizeTimer !== null) {
      clearTimeout(this.#resizeTimer);
      this.#resizeTimer = null;
    }
    this.#resizeObserver?.disconnect();
    this.#resizeObserver = null;
    this.#themeObserver?.disconnect();
    this.#themeObserver = null;
    if (this.#onVisibilityChange !== null) {
      document.removeEventListener('visibilitychange', this.#onVisibilityChange);
      this.#onVisibilityChange = null;
    }
    this.#syncBuffer?.reset();
    this.#syncBuffer = null;
    this.#webgl?.dispose();
    this.#webgl = null;
    this.#ws?.close();
    this.#ws = null;
    this.#terminal?.dispose();
    this.#terminal = null;
    this.#fit = null;
    this.#container = null;
  }

  #createTerminal(
    container: HTMLElement,
    prefs: TerminalPrefs,
    onLink: (target: TerminalLinkTarget) => void,
  ): { readonly terminal: Terminal; readonly fit: FitAddon } {
    const terminal = new Terminal({
      allowProposedApi: true,
      cursorBlink: true,
      customGlyphs: true,
      drawBoldTextInBrightColors: false,
      fontFamily: terminalFontStack(prefs.fontFamily),
      fontSize: prefs.fontSize,
      fontWeight: '400',
      fontWeightBold: '700',
      lineHeight: prefs.lineHeight,
      letterSpacing: 0,
      scrollback: 5000,
      theme: readTerminalTheme(),
      linkHandler: {
        activate: (event, text): void => {
          const active = this.#terminal;
          if (active === null || !shouldActivateTerminalLink(active, event)) return;
          const target = parseOsc8Link(text);
          if (target !== null) onLink(target);
        },
      },
    });
    const fit = new FitAddon();
    terminal.loadAddon(fit);
    // Agent CLIs and ConPTY lay text out with Unicode 11+ widths (an emoji is two cells); xterm defaults to Unicode 6.
    terminal.loadAddon(new Unicode11Addon());
    terminal.unicode.activeVersion = '11';
    terminal.open(container);

    this.#terminal = terminal;
    this.#fit = fit;
    this.#syncRenderer(terminal, prefs.renderer);
    this.#fitAndSend();
    if (!this.#ephemeral) terminal.focus();
    return { terminal, fit };
  }

  #syncRenderer(terminal: Terminal, mode: TerminalPrefs['renderer']): void {
    if (mode === 'webgl' && this.#webgl === null) {
      try {
        const webgl = new WebglAddon();
        webgl.onContextLoss(() => {
          webgl.dispose();
          this.#webgl = null;
          if (!this.#disposed && this.#terminal === terminal) {
            terminal.refresh(0, Math.max(0, terminal.rows - 1));
          }
        });
        terminal.loadAddon(webgl);
        this.#webgl = webgl;
      } catch {
        // Keep DOM renderer when WebGL is unavailable.
      }
    } else if (mode === 'dom' && this.#webgl !== null) {
      this.#webgl.dispose();
      this.#webgl = null;
    }
  }

  #fitAndSend(force = false): void {
    const container = this.#container;
    const fit = this.#fit;
    const terminal = this.#terminal;
    if (container === null || fit === null || terminal === null) return;
    if (container.clientWidth < 40 || container.clientHeight < 40) return;
    const follow =
      terminal.buffer.active.type === 'normal' &&
      ((this.#followedBottom ?? isAtBottom(terminal)) || Date.now() < this.#pinThroughResizeUntil);
    fit.fit();
    if (follow) terminal.scrollToBottom();
    if (this.#ws?.readyState !== WebSocket.OPEN) return;
    if (!force && terminal.cols === this.#lastCols && terminal.rows === this.#lastRows) return;
    this.#lastCols = terminal.cols;
    this.#lastRows = terminal.rows;
    this.#ws.send(JSON.stringify({ type: 'resize', cols: terminal.cols, rows: terminal.rows }));
    // WORKAROUND(@xterm/xterm 5.5 + agy): the program is about to redraw for the new size; keep the bottom
    // through agy's delayed ESC[3J remount.
    if (follow) this.#pinThroughResizeUntil = Date.now() + RESIZE_SCROLL_PIN_WINDOW_MS;
  }

  #syncFonts(terminal: Terminal, prefs: TerminalPrefs): void {
    void loadTerminalFonts(prefs).then(() => {
      if (this.#disposed || this.#terminal !== terminal) return;
      terminal.clearTextureAtlas();
      if (this.#active) this.#fitAndSend();
    });
  }

  #repaintAndFocus(terminal: Terminal, focus: boolean): void {
    requestAnimationFrame(() => {
      if (this.#disposed || !this.#active || this.#terminal !== terminal) return;
      this.#fitAndSend();
      if (this.#webgl !== null) terminal.clearTextureAtlas();
      terminal.refresh(0, Math.max(0, terminal.rows - 1));
      if (this.#pinnedToBottom && terminal.buffer.active.type === 'normal') {
        terminal.scrollToBottom();
      }
      if (focus) terminal.focus();
    });
  }

  #connectSocket(url: string, terminal: Terminal): { readonly ws: WebSocket } {
    const ws = new WebSocket(url);
    ws.binaryType = 'arraybuffer';
    this.#ws = ws;
    const syncBuffer = new SyncOutputBuffer((data) => {
      if (!this.#disposed && this.#terminal === terminal) terminal.write(data);
    });
    this.#syncBuffer = syncBuffer;

    ws.addEventListener('open', () => {
      this.#fitAndSend(true);
    });

    ws.addEventListener('message', (event) => {
      if (event.data instanceof ArrayBuffer) {
        syncBuffer.push(new Uint8Array(event.data));
        return;
      }
      if (typeof event.data !== 'string') return;
      const ctrl = parsePtyControl(event.data);
      if (ctrl?.type === 'replay_start') {
        this.#replaying = true;
        this.#replay = ctrl;
        syncBuffer.reset();
        terminal.reset();
      } else if (ctrl?.type === 'replay_end') {
        syncBuffer.flush();
        const { cols, rows, truncated } = this.#replay;
        const sizeDrift = cols > 0 && (cols !== terminal.cols || rows !== terminal.rows);
        // Clear #replaying only after xterm.js finishes async parsing of the replayed snapshot so
        // historical OSC queries in scrollback never emit replies into a live session's stdin.
        terminal.write('', () => {
          this.#replaying = false;
          // A size drift already makes the program repaint for the resize sent below.
          if (truncated && !sizeDrift) requestFullRepaint(terminal, ws);
        });
        this.#fitAndSend(sizeDrift);
      }
    });

    return { ws };
  }

  /** Fits on the first change (same frame as layout, before Chromium's scroll clamp) and once after RESIZE_SETTLE_MS. */
  #observeResize(container: HTMLElement): void {
    const observer = new ResizeObserver(() => {
      const terminal = this.#terminal;
      if (!this.#active || terminal === null) return;
      this.#followedBottom ??= isAtBottom(terminal);
      if (this.#resizing) {
        this.#pendingResize = true;
        return;
      }
      const first = this.#resizeTimer === null;
      if (this.#resizeTimer !== null) clearTimeout(this.#resizeTimer);
      this.#resizeTimer = setTimeout(() => {
        this.#resizeTimer = null;
        if (this.#active && !this.#resizing) this.#fitAndSend();
        this.#followedBottom = null;
      }, RESIZE_SETTLE_MS);
      if (first) this.#fitAndSend();
    });
    observer.observe(container);
    this.#resizeObserver = observer;
  }

  #observeVisibility(terminal: Terminal): void {
    const onChange = (): void => {
      if (this.#disposed || this.#terminal !== terminal) return;
      if (document.hidden) {
        if (this.#active) this.#pinnedToBottom = isAtBottom(terminal);
      } else if (this.#active) {
        this.#repaintAndFocus(terminal, false);
      }
    };
    document.addEventListener('visibilitychange', onChange);
    this.#onVisibilityChange = onChange;
  }
}

import type { HarnessKind } from './types';

export interface KeyShortcutLike {
  readonly key: string;
  readonly ctrlKey: boolean;
  readonly metaKey: boolean;
  readonly altKey: boolean;
  readonly shiftKey: boolean;
}

export interface TerminalKeyEventLike extends KeyShortcutLike {
  readonly type: string;
  readonly code?: string;
  readonly isComposing?: boolean;
}

export type TerminalKeyOverride =
  | { readonly action: 'pass' }
  | { readonly action: 'bubble' }
  | { readonly action: 'suppress' }
  | { readonly action: 'send'; readonly data: string };

const GUARDED_STANDALONE_KEYS = new Set(['w', 't', 'n', 'r']);

/**
 * xterm.js 5.x sends plain CR (`\r`) for Shift+Enter, causing interactive agent TUIs to submit
 * instead of inserting a newline. Line feed (`\n` / Ctrl+J) passes cleanly through Windows ConPTY
 * and POSIX PTYs and inserts a newline across Claude Code, Codex, Pi, and Antigravity without colliding
 * with Pi's Alt+Enter (`\x1b\r`) follow-up binding or leaking Kitty CSI-u codes into shells.
 * Ctrl+` bubbles to the workbench so it toggles the side terminal even when a terminal has focus.
 */
export function resolveTerminalKeyOverride(event: TerminalKeyEventLike, harness: HarnessKind): TerminalKeyOverride {
  if (event.isComposing === true) return { action: 'pass' };
  const isSideTermChord =
    (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey && event.code === 'Backquote';
  if (isSideTermChord) return { action: 'bubble' };
  if (harness === 'shell') return { action: 'pass' };
  const isShiftEnter = event.key === 'Enter' && event.shiftKey && !event.ctrlKey && !event.altKey && !event.metaKey;
  if (!isShiftEnter) return { action: 'pass' };
  if (event.type === 'keydown') return { action: 'send', data: '\n' };
  return { action: 'suppress' };
}

/**
 * Ctrl+Shift+P (⌘⇧P) opens the command palette from anywhere, a focused terminal included: xterm.js turns a plain
 * Ctrl+letter into a control character for the PTY and stops the event, but leaves Ctrl+Shift+letter chords to the
 * page, so no terminal program loses a key. Plain Ctrl+K (veil-ui's palette chord) therefore only fires outside it.
 */
export function isPaletteChord(
  event: KeyShortcutLike & { readonly code?: string; readonly repeat?: boolean },
): boolean {
  if (!(event.ctrlKey || event.metaKey) || !event.shiftKey || event.altKey || event.repeat === true) return false;
  return event.code === 'KeyP' || event.key.toLowerCase() === 'p';
}

/** Detects whether the app is running inside an installed standalone PWA window. */
export function isStandaloneDisplayMode(): boolean {
  try {
    return globalThis.matchMedia('(display-mode: standalone)').matches;
  } catch {
    return false;
  }
}

/**
 * In an installed Chromium standalone PWA window, browser-reserved shortcuts pass to the page first.
 * Inside xterm.js those keys are forwarded to the PTY; outside xterm.js an unhandled Ctrl+W/T/N/R
 * would bubble back to Chromium and close/reload the window. Keep Ctrl+Shift+R (hard reload) and
 * Alt+F4 / DevTools untouched.
 */
export function shouldGuardStandaloneShortcut(event: KeyShortcutLike, isStandalone: boolean): boolean {
  if (!isStandalone || event.altKey) return false;
  if (!event.ctrlKey && !event.metaKey) return false;
  const key = event.key.toLowerCase();
  if (!GUARDED_STANDALONE_KEYS.has(key)) return false;
  // Let Ctrl+Shift+R perform an intentional hard reload.
  if (key === 'r' && event.shiftKey) return false;
  return true;
}

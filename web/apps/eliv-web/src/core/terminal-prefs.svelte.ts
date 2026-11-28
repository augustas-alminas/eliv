import type { TerminalPrefs, TerminalRenderer, UiPublic } from './types';

export const TERMINAL_FONT_PRESETS: readonly { readonly value: string; readonly label: string }[] = [
  { value: 'Cascadia Mono', label: 'Cascadia Mono (NF fallback)' },
  { value: 'Hack Nerd Font Mono', label: 'Hack Nerd Font Mono' },
  { value: 'CaskaydiaMono Nerd Font', label: 'CaskaydiaMono Nerd Font' },
  { value: 'JetBrainsMono Nerd Font', label: 'JetBrainsMono Nerd Font' },
  { value: 'FiraCode Nerd Font', label: 'FiraCode Nerd Font' },
  { value: 'MesloLGS NF', label: 'MesloLGS NF' },
  { value: 'JetBrains Mono', label: 'JetBrains Mono' },
  { value: 'IBM Plex Mono', label: 'IBM Plex Mono' },
  { value: 'Consolas', label: 'Consolas' },
];

export const TERMINAL_LINE_HEIGHTS: readonly { readonly value: string; readonly label: string }[] = [
  { value: '1', label: '1.0 (flush)' },
  { value: '1.05', label: '1.05 (tight)' },
  { value: '1.1', label: '1.1 (balanced)' },
  { value: '1.2', label: '1.2 (relaxed)' },
];

const KEY_FAMILY = 'eliv.term.fontFamily';
const KEY_SIZE = 'eliv.term.fontSize';
const KEY_LINE = 'eliv.term.lineHeight';
const KEY_RENDERER = 'eliv.term.renderer';
const KEY_WIDE_LAYOUT = 'eliv.term.wideLayout';

/** A solo Terminal on a very wide window: a centered reading column, or the full width. */
export type TerminalWideLayout = 'center' | 'fill';

function readString(key: string, fallback: string): string {
  try {
    const val = globalThis.localStorage.getItem(key);
    return val !== null && val.trim() !== '' ? val : fallback;
  } catch {
    return fallback;
  }
}

function readNum(key: string, fallback: number, min: number, max: number): number {
  try {
    const raw = globalThis.localStorage.getItem(key);
    const num = raw === null ? Number.NaN : Number(raw);
    if (Number.isFinite(num)) return Math.min(max, Math.max(min, num));
  } catch {
    // Ignore storage error.
  }
  return fallback;
}

function writeKey(key: string, value: string): void {
  try {
    globalThis.localStorage.setItem(key, value);
  } catch {
    // Ignore storage error.
  }
}

export function terminalFontStack(primary: string): string {
  const clean = primary.trim() === '' ? 'Cascadia Mono' : primary.trim();
  return `'${clean}', 'CaskaydiaMono Nerd Font', 'Hack Nerd Font Mono', 'JetBrainsMono Nerd Font', 'Symbols Nerd Font Mono', 'Cascadia Mono', 'JetBrains Mono', Consolas, ui-monospace, monospace`;
}

export class TerminalPrefsStore {
  fontFamily = $state(readString(KEY_FAMILY, 'Cascadia Mono'));
  fontSize = $state(readNum(KEY_SIZE, 14, 11, 22));
  lineHeight = $state(readNum(KEY_LINE, 1, 1, 1.4));
  renderer = $state<TerminalRenderer>(readString(KEY_RENDERER, 'webgl') === 'dom' ? 'dom' : 'webgl');
  wideLayout = $state<TerminalWideLayout>(readString(KEY_WIDE_LAYOUT, 'center') === 'fill' ? 'fill' : 'center');

  readonly value = $derived<TerminalPrefs>({
    fontFamily: this.fontFamily,
    fontSize: this.fontSize,
    lineHeight: this.lineHeight,
    renderer: this.renderer,
  });

  seedDefaults(ui: UiPublic): void {
    try {
      if (globalThis.localStorage.getItem(KEY_FAMILY) === null && ui.font_family !== '') {
        this.fontFamily = ui.font_family;
      }
      if (globalThis.localStorage.getItem(KEY_SIZE) === null && ui.font_size >= 11) {
        this.fontSize = Math.max(14, ui.font_size);
      }
      if (globalThis.localStorage.getItem(KEY_LINE) === null && ui.line_height >= 1) {
        this.lineHeight = ui.line_height;
      }
      if (globalThis.localStorage.getItem(KEY_RENDERER) === null) {
        this.renderer = ui.renderer === 'dom' ? 'dom' : 'webgl';
      }
    } catch {
      // Ignore storage error.
    }
  }

  setFontFamily(family: string): void {
    this.fontFamily = family;
    writeKey(KEY_FAMILY, family);
  }

  setFontSize(size: number): void {
    const clamped = Math.min(22, Math.max(11, Math.round(size)));
    this.fontSize = clamped;
    writeKey(KEY_SIZE, String(clamped));
  }

  setLineHeight(height: number): void {
    const clamped = Math.min(1.4, Math.max(1, height));
    this.lineHeight = clamped;
    writeKey(KEY_LINE, String(clamped));
  }

  setRenderer(renderer: TerminalRenderer): void {
    this.renderer = renderer;
    writeKey(KEY_RENDERER, renderer);
  }

  setWideLayout(layout: TerminalWideLayout): void {
    this.wideLayout = layout;
    writeKey(KEY_WIDE_LAYOUT, layout);
  }
}

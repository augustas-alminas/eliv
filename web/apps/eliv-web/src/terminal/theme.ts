/* oxlint-disable typescript/prefer-readonly-parameter-types -- reads browser CSSStyleDeclaration */
import type { ITheme } from '@xterm/xterm';

function readVar(styles: CSSStyleDeclaration, name: string, fallback: string): string {
  const value = styles.getPropertyValue(name).trim();
  return value === '' ? fallback : value;
}

function isDarkTheme(): boolean {
  const attr = document.documentElement.dataset['theme'];
  if (attr === 'dark') return true;
  if (attr === 'light') return false;
  return globalThis.matchMedia('(prefers-color-scheme: dark)').matches;
}

const DARK_ANSI: Readonly<ITheme> = {
  black: '#1c1b20',
  red: '#d96b73',
  green: '#63b083',
  yellow: '#d4a259',
  blue: '#6e9be0',
  magenta: '#a88fd4',
  cyan: '#5eb3b3',
  white: '#d8d5e0',
  brightBlack: '#6b6874',
  brightRed: '#ea8b92',
  brightGreen: '#81ca9e',
  brightYellow: '#e6bd7c',
  brightBlue: '#8fb7f2',
  brightMagenta: '#c3afe8',
  brightCyan: '#80cfcf',
  brightWhite: '#f7f5fc',
};

const LIGHT_ANSI: Readonly<ITheme> = {
  black: '#242228',
  red: '#a6363f',
  green: '#2b6b45',
  yellow: '#8a5a12',
  blue: '#355c99',
  magenta: '#654c8a',
  cyan: '#246b70',
  white: '#d5d3dc',
  brightBlack: '#6f6d75',
  brightRed: '#c24852',
  brightGreen: '#378255',
  brightYellow: '#a36c1b',
  brightBlue: '#4672b5',
  brightMagenta: '#7c5fa6',
  brightCyan: '#2e8389',
  brightWhite: '#1f1d21',
};

const ANSI_KEYS = [
  'black',
  'red',
  'green',
  'yellow',
  'blue',
  'magenta',
  'cyan',
  'white',
  'brightBlack',
  'brightRed',
  'brightGreen',
  'brightYellow',
  'brightBlue',
  'brightMagenta',
  'brightCyan',
  'brightWhite',
] as const;

export function readTerminalTheme(): ITheme {
  const styles = globalThis.getComputedStyle(document.documentElement);
  const dark = isDarkTheme();
  const bg = readVar(styles, '--vl-sunken', '#100f12');
  // At night, long agent output reads in secondary ink (~Lc 76), like VS Code's terminal, not primary ink (Lc 90).
  const fg = dark ? readVar(styles, '--vl-ink-2', '#d0cdd5') : readVar(styles, '--vl-ink', '#1f1d21');
  const cursor = readVar(styles, '--vl-accent-fill', '#d6c9f0');
  const selection = readVar(styles, '--vl-accent-soft', '#24202c');
  const ansi = dark ? DARK_ANSI : LIGHT_ANSI;

  return {
    ...ansi,
    background: bg,
    foreground: fg,
    cursor,
    cursorAccent: bg,
    selectionBackground: selection,
  };
}

let probeEl: HTMLSpanElement | null = null;

function channelTo16BitHex(channel: string): string {
  return Math.trunc(Number(channel)).toString(16).padStart(2, '0').repeat(2);
}

function cssColorToOscRgb(color: string): string | null {
  const hex = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/iu.exec(color.trim());
  if (hex?.[1] !== undefined && hex[2] !== undefined && hex[3] !== undefined) {
    const r = hex[1].toLowerCase();
    const g = hex[2].toLowerCase();
    const b = hex[3].toLowerCase();
    return `rgb:${r}${r}/${g}${g}/${b}${b}`;
  }
  if (typeof document === 'undefined') return null;
  if (probeEl === null) {
    probeEl = document.createElement('span');
    probeEl.style.display = 'none';
    document.body.append(probeEl);
  }
  probeEl.style.color = color;
  const computed = globalThis.getComputedStyle(probeEl).color;
  const rgb = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/u.exec(computed);
  if (rgb?.[1] === undefined || rgb[2] === undefined || rgb[3] === undefined) return null;
  return `rgb:${channelTo16BitHex(rgb[1])}/${channelTo16BitHex(rgb[2])}/${channelTo16BitHex(rgb[3])}`;
}

/** Formats an OSC 10/11/4 color query response (`ESC ] <code> ; rgb:rrrr/gggg/bbbb BEL`) from the active theme. */
export function buildOscColorReply(code: 4 | 10 | 11, data: string): string | null {
  const theme = readTerminalTheme();
  if (code === 10 || code === 11) {
    if (data.trim() !== '?') return null;
    const raw = code === 10 ? theme.foreground : theme.background;
    if (raw === undefined) return null;
    const spec = cssColorToOscRgb(raw);
    return spec === null ? null : `\u001B]${String(code)};${spec}\u0007`;
  }
  const match = /^(\d+);\?$/u.exec(data.trim());
  if (match?.[1] === undefined) return null;
  const index = Math.trunc(Number(match[1]));
  const key = ANSI_KEYS[index];
  if (key === undefined) return null;
  const raw = theme[key];
  if (raw === undefined) return null;
  const spec = cssColorToOscRgb(raw);
  return spec === null ? null : `\u001B]4;${String(index)};${spec}\u0007`;
}

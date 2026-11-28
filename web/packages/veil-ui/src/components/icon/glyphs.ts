/* Veil's icons: a stroke set drawn on a 24-unit grid for this system, no third-party set. Each glyph is
   its shapes; Icon.svelte strokes them in the text's colour. A drawing's own coordinates are the one place
   numbers live outside the tokens. */

export type Shape =
  | { readonly path: string; readonly heavy?: true }
  | { readonly circle: readonly [cx: number, cy: number, r: number] }
  | { readonly rect: readonly [x: number, y: number, width: number, height: number, rx: number] }
  | { readonly ellipse: readonly [cx: number, cy: number, rx: number, ry: number] };

export const GLYPHS = {
  'chevron-right': [{ path: 'M9 6l6 6-6 6' }],
  'chevron-left': [{ path: 'M15 6l-6 6 6 6' }],
  'chevron-down': [{ path: 'M6 9l6 6 6-6' }],
  'chevron-up': [{ path: 'M6 15l6-6 6 6' }],
  'arrow-left': [{ path: 'M19 12H5M12 19l-7-7 7-7' }],
  'arrow-right': [{ path: 'M5 12h14M12 5l7 7-7 7' }],
  'arrow-up': [{ path: 'M12 19V5M5 12l7-7 7 7' }],
  check: [{ path: 'M5 12.5l4.5 4.5L19 7' }],
  x: [{ path: 'M6 6l12 12M18 6L6 18' }],
  plus: [{ path: 'M12 5v14M5 12h14' }],
  minus: [{ path: 'M5 12h14' }],
  search: [{ circle: [11, 11, 6.5] }, { path: 'M16 16l4 4' }],
  alert: [{ path: 'M12 4L21.5 20H2.5Z' }, { path: 'M12 10v4.5M12 17.4v.1' }],
  info: [{ circle: [12, 12, 9] }, { path: 'M12 11v6M12 7.6v.1' }],
  'circle-check': [{ circle: [12, 12, 9] }, { path: 'M8 12.5l2.7 2.7L16 9.8' }],
  'circle-x': [{ circle: [12, 12, 9] }, { path: 'M9 9l6 6M15 9l-6 6' }],
  refresh: [{ path: 'M20 11A8 8 0 0 0 5.4 6.5L4 8M4 4v4h4M4 13a8 8 0 0 0 14.6 4.5L20 16M20 20v-4h-4' }],
  copy: [{ rect: [8, 8, 12, 12, 2] }, { path: 'M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2' }],
  external: [{ path: 'M14 4h6v6M20 4l-9 9M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4' }],
  download: [{ path: 'M12 4v11M7 10l5 5 5-5M5 20h14' }],
  upload: [{ path: 'M12 20V9M7 14l5-5 5 5M5 4h14' }],
  play: [{ path: 'M8 5.5v13l10.5-6.5Z' }],
  pause: [{ path: 'M8 5v14M16 5v14' }],
  stop: [{ rect: [6, 6, 12, 12, 1.5] }],
  trash: [{ path: 'M4 7h16M10 11v6M14 11v6M6 7l1 12a2 2 0 0 0 2 2h6a2 2 0 0 0 2-2l1-12M9 7V4h6v3' }],
  sliders: [{ path: 'M4 7h10M18 7h2M16 5v4M4 17h2M10 17h10M8 15v4' }],
  terminal: [{ path: 'M5 7l5 5-5 5M12 18h7' }],
  server: [{ rect: [4, 4, 16, 7, 2] }, { rect: [4, 13, 16, 7, 2] }, { path: 'M8 7.5h.1M8 16.5h.1' }],
  phone: [{ rect: [7, 2.5, 10, 19, 2] }, { path: 'M11 18h2' }],
  monitor: [{ rect: [3, 4, 18, 12, 2] }, { path: 'M9 20h6M12 16v4' }],
  link: [{ path: 'M10 14a4 4 0 0 0 5.7 0l3-3A4 4 0 0 0 13 5.3l-1 1M14 10a4 4 0 0 0-5.7 0l-3 3a4 4 0 0 0 5.7 5.7l1-1' }],
  key: [{ circle: [8, 15, 4] }, { path: 'M10.8 12.2L20 3M17 6l2 2M15 8l2 2' }],
  shield: [{ path: 'M12 3l7 3v6c0 4.5-3 7.5-7 9-4-1.5-7-4.5-7-9V6Z' }],
  clock: [{ circle: [12, 12, 9] }, { path: 'M12 7v5l3 2' }],
  commit: [{ circle: [12, 12, 3.5] }, { path: 'M3 12h5.5M15.5 12H21' }],
  branch: [
    { circle: [6, 5.5, 2.2] },
    { circle: [6, 18.5, 2.2] },
    { circle: [18, 8, 2.2] },
    { path: 'M6 7.7v8.6M18 10.2c0 4-6 3.5-11.3 6.6' },
  ],
  pr: [
    { circle: [6, 6, 2.2] },
    { circle: [6, 18, 2.2] },
    { circle: [18, 18, 2.2] },
    { path: 'M6 8.2v7.6M13 6h3a2 2 0 0 1 2 2v7.8M15 4l-2 2 2 2' },
  ],
  'pr-draft': [
    { circle: [6, 6, 2.2] },
    { circle: [6, 18, 2.2] },
    { circle: [18, 18, 2.2] },
    { path: 'M6 8.2v7.6' },
    { path: 'M18 6.5h.1M18 11.5h.1', heavy: true },
  ],
  'pr-merged': [
    { circle: [6, 6, 2.2] },
    { circle: [6, 18, 2.2] },
    { circle: [18, 18, 2.2] },
    { path: 'M6 8.2v7.6M6 8.5c0 5.5 4.3 9.5 9.8 9.5' },
  ],
  'pr-closed': [
    { circle: [6, 6, 2.2] },
    { circle: [6, 18, 2.2] },
    { circle: [18, 18, 2.2] },
    { path: 'M6 8.2v7.6M18 12v3.8M15.5 5.5l5 5M20.5 5.5l-5 5' },
  ],
  box: [{ path: 'M12 3l8 4.5v9L12 21l-8-4.5v-9ZM4 7.5l8 4.5 8-4.5M12 12v9' }],
  file: [{ path: 'M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8ZM14 3v5h5' }],
  folder: [{ path: 'M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z' }],
  'folder-open': [
    { path: 'M3 17.5V7a2 2 0 0 1 2-2h4l2 2h7a2 2 0 0 1 2 2v2' },
    { path: 'M3 17.5A1.5 1.5 0 0 0 4.5 19h13.4a1.5 1.5 0 0 0 1.4-1L21.5 11H6.2a1.5 1.5 0 0 0-1.4 1Z' },
  ],
  eye: [{ path: 'M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12Z' }, { circle: [12, 12, 3] }],
  filter: [{ path: 'M4 5h16l-6 7.5V19l-4 1.5v-8Z' }],
  more: [{ path: 'M5 12h.1M12 12h.1M19 12h.1', heavy: true }],
  sort: [{ path: 'M7 4v16M3.5 16.5L7 20l3.5-3.5M17 20V4M13.5 7.5L17 4l3.5 3.5' }],
  cpu: [
    { rect: [6, 6, 12, 12, 2] },
    { rect: [9.5, 9.5, 5, 5, 0] },
    { path: 'M9 2.5v3M15 2.5v3M9 18.5v3M15 18.5v3M2.5 9h3M2.5 15h3M18.5 9h3M18.5 15h3' },
  ],
  activity: [{ path: 'M3 12h4l3-8 4 16 3-8h4' }],
  bell: [{ path: 'M6 16v-5a6 6 0 0 1 12 0v5l1.5 2h-15ZM10 20.5a2 2 0 0 0 4 0' }],
  moon: [{ path: 'M20 14.5A8 8 0 0 1 9.5 4 8 8 0 1 0 20 14.5Z' }],
  sun: [
    { circle: [12, 12, 4] },
    {
      path: 'M12 2.5v2M12 19.5v2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M2.5 12h2M19.5 12h2M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4',
    },
  ],
  menu: [{ path: 'M4 7h16M4 12h16M4 17h16' }],
  inbox: [{ path: 'M3 13l3-8h12l3 8v5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2ZM3 13h5l1.5 2.5h5L16 13h5' }],
  layers: [{ path: 'M12 3l9 5-9 5-9-5ZM3 12.5l9 5 9-5M3 16.5l9 5 9-5' }],
  fold: [{ path: 'M3.5 12h17M7.5 3.5l4.5 4.5 4.5-4.5M7.5 20.5l4.5-4.5 4.5 4.5' }],
  signal: [{ path: 'M2 9a14.5 14.5 0 0 1 20 0M5 12.5a10 10 0 0 1 14 0M8.5 16a5 5 0 0 1 7 0M12 19.5h.1' }],
  user: [{ circle: [12, 8, 4] }, { path: 'M4 20a8 8 0 0 1 16 0' }],
  tag: [{ path: 'M3 12V4h8l10 10-8 8ZM7.5 8h.1' }],
  book: [{ path: 'M5 4h10a3 3 0 0 1 3 3v13H8a3 3 0 0 1-3-3ZM5 17a3 3 0 0 1 3-3h10' }],
  message: [{ path: 'M4 5h16v11H9l-5 4Z' }],
  lock: [{ rect: [5, 11, 14, 10, 2] }, { path: 'M8 11V8a4 4 0 0 1 8 0v3' }],
  calendar: [{ rect: [4, 5, 16, 16, 2] }, { path: 'M4 10h16M9 3v4M15 3v4' }],
  pin: [{ path: 'M12 21s-6.5-6-6.5-11a6.5 6.5 0 0 1 13 0c0 5-6.5 11-6.5 11Z' }, { circle: [12, 10, 2.5] }],
  scale: [{ path: 'M12 4v16M7 20h10M5 7h14M5 7l-2.5 6a3 3 0 0 0 5 0ZM19 7l-2.5 6a3 3 0 0 0 5 0Z' }],
  database: [
    { ellipse: [12, 6, 7.5, 2.8] },
    { path: 'M4.5 6v12c0 1.5 3.4 2.8 7.5 2.8s7.5-1.3 7.5-2.8V6M4.5 12c0 1.5 3.4 2.8 7.5 2.8s7.5-1.3 7.5-2.8' },
  ],
} as const satisfies Record<string, readonly Shape[]>;

export type IconName = keyof typeof GLYPHS;

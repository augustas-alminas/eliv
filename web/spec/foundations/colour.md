# Colour

## Scales

Six hues, twelve steps each, for each theme, solved in OKLCH (`tools/scales.ts`):

- **gray** (hue 300, chroma under 0.01): a near-neutral tinted toward the accent;
- **accent** (a muted violet, hue 300, chroma 0.075 by day and 0.055 at night);
- **green**, **amber**, **red** and **blue** for states, each muted (chroma 0.075 to 0.12), red turned toward rose.

A step means the same lightness in every hue, so a hover is a hover and a ground is a ground whatever the colour. A
hue's chroma at each step is a fixed share of its peak, so a quiet hue has quiet washes too.

There are no strong blues or reds. The system is neutral with one quiet colour, and its states are as quiet as they
can be while still reading.

| Step | Job                                                                  |
| ---- | -------------------------------------------------------------------- |
| 1–2  | the window's grounds                                                 |
| 3–5  | element grounds: tinted states, selected rows, hover                 |
| 6–8  | lines: hairline, stronger divider, disabled ink                      |
| 9    | neutral: the control edge · hue: the solid fill                      |
| 10   | neutral: meta text · hue: the fill's hover                           |
| 11   | neutral: secondary text · hue: the hue's text on grounds             |
| 12   | primary text                                                         |
| mark | a hue as a mark (status dot, progress fill, focus ring, accent edge) |

The mark is its own lightness because a mark sits on hairlines and grounds and must reach 3:1 there, while the fill
must carry text. One step cannot do both in a dark theme.

Disabled ink has its own lightness as well (0.78 by day): step 8 put a disabled field's words at Lc 26 on the
sunken well, under the floor of 30.

The accent's fill has its own lightness: deep by day with white text, pale at night with dark text (`on-accent` is
the darkest ground there). The states' fills stay mid-dark with white text in both themes.

## Roles

Components read roles, never steps or values. The roles and their steps are defined in the `ROLES` table in
`tools/scales.ts` and generated into `tokens.css`.

- **Grounds:** `ground` (the window), `surface` (panels, tables, fields), `nav` (the sidebar), `sunken` (code, tracks),
  `hover`, `pressed`, `selected`.
- **Lines:** `line` (a hairline), `line-strong` (a secondary button's edge, a dashed placeholder), `line-control`
  (where a field is).
- **Ink:** `ink`, `ink-2`, `ink-3`, `ink-disabled`.
- **Accent:** `accent-fill` and its hover, `on-accent`, `accent-ink`, `accent-soft` and its ink, `accent-edge`, `focus`.
- **States:** for each of `ok`, `warn`, `fail`, `info` and `neutral`, a `-dot` (the mark), a `-bg` and an `-ink`.
  A danger button is the soft red of `fail-bg` and `fail-ink`, not a fill; `danger-fill` is kept for the one count
  that must stand out, the badge.
- **Others:** `inverse` and `on-inverse` (toasts), `diff-add-bg` and `diff-del-bg` with their marks, `scrim`,
  `topbar-veil`, `shadow-raise` and `shadow-pop`.

## The laws, and the tests that hold them

- **Text, APCA 0.0.98G** (`veil-tokens/src/tests/readability.test.ts`): primary text Lc 90, secondary 75, meta and
  labels 60, a disabled label 30, on every ground a component sets it on, in both themes. At night meta and labels
  may sit at Lc 50 (`readingsIn` in `law.ts`): at 60 they read nearly as loud as secondary text, and the page loses its
  order. Dark tools put muted text near Lc 45–50; 50 is the system's line.
- **Text sits at its floor, not above it.** At night step 12 is 0.93, Lc 90 on the tinted grounds; at 0.965 primary
  text read at Lc 99 and glared. A hue's text drops to 0.86 so it can carry its hue instead of washing out.
- **Non-text, WCAG 2.2 SC 1.4.11** (`edges.test.ts`): a control's edge, the focus ring, the accent edge, every status
  dot and every progress fill reach 3:1 against what they sit on.
- **One dark palette** (`themes.test.ts`): the dark block is written twice, once for the system setting and once for
  an explicit choice, and the two must be identical; every light colour role has a dark value.
- **No hand edits** (`drift.test.ts`): `tokens.css` matches the scales exactly.

## Use

- One accent, and it means "act here" or "this one". It never decorates.
- A state is never shown by colour alone: a status pairs its mark with a word, a log level is written out, and a diff
  line carries its sign.
- No opacity on text. A dimmed word is measured nowhere. A key hint dimmed with opacity fell to Lc 40 in dark mode this
  way, so dimming is a role, measured like every other.

# Type

**IBM Plex Sans** for words, as the variable cut, so its Text weight (450) exists. **IBM Plex Mono** for figures that
are copied or matched: hashes, versions in tags, paths, commands, logs. Both are SIL OFL 1.1, latin and latin-ext,
bundled in `veil-tokens/src/fonts/` and loaded with blocking display, because a tool that swaps faces mid-read moves
every column it aligned.

## Roles

Components name a role (`font: var(--vl-type-body)`), never a size. Leadings sit on the 4px grid.

| Role       | Weight · size / leading | For                                            |
| ---------- | ----------------------- | ---------------------------------------------- |
| `display`  | 600 · 32 / 40           | a prominent figure or hero count               |
| `title-1`  | 600 · 24 / 32           | a page's title                                 |
| `heading`  | 600 · 20 / 28           | a long document's section                      |
| `title-2`  | 600 · 16 / 24           | a section, a record in a detail pane, a dialog |
| `title-3`  | 600 · 14 / 20           | a group of rows                                |
| `label`    | 500 · 14 / 20           | a row's title, a button, a tab, a list item    |
| `body`     | 450 · 14 / 20           | reading text, field values, menu items         |
| `label-sm` | 500 · 13 / 16           | a field's label, a segment, a small button     |
| `body-sm`  | 450 · 13 / 20           | a row's description, a table cell, a status    |
| `caption`  | 500 · 12 / 16           | a count, a hint beside a control               |
| `overline` | the caption, by default | a column head, a sidebar section, an outline   |
| `key`      | the body, by default    | a record's key, beside its value               |
| `meta`     | 450 · 12 / 16           | a time, a second line in a cell                |
| `mono`     | Mono 400 · 13 / 20      | identifiers, code, logs, diffs                 |
| `mono-sm`  | Mono 400 · 12 / 16      | a tag, a key cap                               |
| `prose`    | 450 · 16 / 26           | long-form reading at a 72ch measure            |

`overline` and `key` exist so a register can set them apart: their own face, size, case (`--vl-case-overline`) and
tracking (`--vl-tracking-overline`). By default they read as the caption and the body.

## Rules

- **Sentence case everywhere.** No uppercase labels and no letter-spaced small caps; a column head, a section and a
  group heading read as words.
- **Hierarchy from size and ink first.** A row is a `label` title in `ink`, a `body-sm` description in `ink-2`, and
  `meta` in `ink-3`. Weight 600 is for titles only, never for statuses, tags or buttons.
- **Numbers in sans, aligned.** Counts, sizes, durations and times use Plex Sans with tabular figures. Mono is for
  what is copied or matched character by character.
- **Nothing thin, nothing synthesized.** Plex has a real italic, and no bold or italic is faked (`font-synthesis:
none` in the reset).
- **Touch sizes raise controls, not the type scale.** Text stays on its roles under a coarse pointer; only what is
  typed into grows, to 16px, through `--vl-text-base`.

## Candidate registers

Three candidate registers re-skin every component: `packages/veil-tokens/src/registers.css`,
set by `data-register` on the root. Each
changes faces, type roles, labels, density, corners and the sidebar's ground. Colour stays the system's. Every
register face ships its real italic, since the reset forbids a synthesized one.

- **Grid:** Geist and Geist Mono, a large light title, uppercase mono overlines and keys, white everywhere, no
  corners. It departs from the sentence-case rule above, and the pick decides which holds.
- **Studio:** Geist and Geist Mono, sentence-case overlines, taller rows, a tinted sidebar, 3 to 4px corners.
- **Terminal:** Inter Tight for titles and body text, JetBrains Mono for controls, labels, keys and every small line
  (hints, descriptions, cells), compact rows, a tinted sidebar, no corners. Labels keep their own case: a first cut
  lowercased them, which turned "MB" into millibits and "SDK" into a word.

`tests/registers.test.ts` holds each register to the readability and non-text laws with its re-pointed grounds, and
fails anything else in the file: a selector that is not a register's, a token `tokens.css` does not define, a
pointer to nothing, a colour it cannot read, a touch size outside the fine-pointer query, or text under 12px. It
caught the first Studio and Terminal tinting the whole page, which put disabled text under Lc 30, so only their
sidebar is tinted.

# Icons

A stroke set of 67 glyphs drawn for this system on a 24-unit grid (`veil-ui/src/components/icon/glyphs.ts`): no
third-party set. Glyphs are data (paths, circles, rectangles, ellipses), and `Icon.svelte` strokes them at 1.6 units in
the text's colour, with square caps and mitred joins: at 16px that is a one-pixel line, crisp at 1x.

- **Sizes:** 16px beside body text, 20px in an identity or a row's lead, 28px alone in an empty state.
- **An icon beside a word is decorative and silent.** An icon alone is named, and an icon button carries its label as
  its accessible name.
- **Every glyph fits its square** with room for its stroke. `glyphs.test.ts` walks each path command by command,
  including arcs by their true centre, and fails on a point the viewBox would clip.
- **A new glyph** follows the set's grammar: a 2-unit margin, strokes only, no fills, square ends, and one idea per
  glyph.

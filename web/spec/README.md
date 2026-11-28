# Veil

> A design system for desktop developer tools: consoles, instruments, triage, docs. Square, measured, minimal.

## Status

**A baseline, to be adapted.** Everything here is a candidate. The colour is a muted violet over violet-tinted greys
(`foundations/colour.md`). Three candidate registers are defined in `packages/veil-tokens/src/registers.css`
(`foundations/type.md`, Candidate registers), applied via `data-register`.

This tree describes the register tools are built in, and holds no app's structure.

## Authority map

- **`packages/veil-tokens` owns values.** Colour roles are steps of the scales in `tools/scales.ts`, which writes the
  colour blocks of `tokens.css`; `tests/drift.test.ts` fails on a hand edit. Every other value is a token there too.
- **This tree owns the system's description:** principles, foundations, what each component is for, and what the
  system never does.
- **`component-map.md` is where the description meets the code.** `packages/veil-ui`'s test asserts it in both
  directions.
- **`packages/veil-ui` implements; apps consume.** A component changes here first when its purpose changes.
- **`packages/architecture` holds the workspace-wide rules** no single package can see: every motion gated on
  reduced motion, one stylesheet per class, inline script mass, surface boundaries, and the copy check.

## Principles

1. **Plain technical words.** The interface says what a thing is and what happens: "Session stopped", "Delete
   profile", "Signature check failed for v0.2.0". Never vague metaphors or personifying words. Remembering this while writing does
   not hold it, so `foundations/content.md` carries a check that runs before anything ships.
2. **Hierarchy from size and ink, not from bolding everything.** Body text is Plex's Text weight (450), labels 500,
   titles 600. Nothing is thin: a thin face reads poorly on desktop screens. Nothing is heavy by default either.
3. **Rows, not grids of figures.** A settings page is groups of rows: words left, control right. A record window
   built as a grid of stats does not feel good to use.
4. **Less, structured better.** No box inside a box, each state said once, one primary act per view.
5. **Square.** Containers have square corners, and controls 2px; nothing rounds past 3px. No pills, blobs or bubbles.
6. **Truthful status.** A state is a mark and a word, never a colour alone; "Not checked" is a state of its own.
7. **Measured, not eyeballed.** Every text pair meets APCA's floors in both themes. Every field's edge, the focus
   ring and every indicator meet WCAG 2.2's 3:1 non-text contrast; a button's edge does not need to, since its label
   identifies it. Every value is a token, every token is defined, and every component is described. Tests hold each
   of these.
8. **Desktop first, never desktop only.** Pointer sizes by default, 44px touch sizes under a coarse pointer, and a
   one-column layout down to 320px.

## Reading order

`foundations/` (colour, type, layout, icons, content) → `component-map.md` → `anti-patterns.md` before inventing
anything.

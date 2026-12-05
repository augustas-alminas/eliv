# Veil

A design system for desktop developer tools: square, measured, minimal, with one muted violet accent over
violet-tinted greys. It arrives as a baseline to adapt, with every rule held by a test.

It is a self-contained pnpm workspace, separate from the rest of the repository's build, so it can move wherever the
app's frontend ends up.

## Layout

| Path                    | What it is                                                                                     |
| ----------------------- | ---------------------------------------------------------------------------------------------- |
| `spec/`                 | the description: principles, foundations, the component map, anti-patterns. Start here.        |
| `spec/tools/scales.ts`  | the OKLCH generator that writes the colour roles in `tokens.css`                               |
| `packages/veil-tokens`  | every value as a CSS custom property (`--vl-*`), the reset, fonts, and the candidate registers |
| `packages/veil-ui`      | 81 Svelte 5 components, one folder each: markup, stylesheet, control, `index.ts`               |
| `packages/veil-graph`   | optional Veil node-graph primitives and headless canvas engine (`veil-tokens` + `veil-ui`)     |
| `packages/architecture` | workspace-wide rules no single package can see                                                 |
| `apps/eliv-web`         | the ELIV Svelte 5 web workbench consuming `veil-tokens` and `veil-ui`                          |
| `apps/veil-specimen`    | dev-only interactive component & `veil-graph` specimen across Light/Dark and all 3 registers   |

## Commands

```sh
pnpm install
pnpm dev      # eliv-web dev server
pnpm specimen # veil-specimen interactive gallery
pnpm gate     # format, type-aware lint, svelte-check, build, tests: the one definition of green
```

## What the tests hold

- **Contrast:** every text pair at APCA's floors, and every edge, focus ring and mark at WCAG 2.2's 3:1, in both
  themes and every register (`veil-tokens`).
- **Values:** colour tokens match the generator exactly; components use no raw px, ms or colour, and read no token that
  does not exist (`veil-tokens`, `veil-ui`).
- **Description:** `spec/component-map.md` and `veil-ui`'s component folders match in both directions.
- **Architecture:** every motion gated on reduced motion; one stylesheet per class; inline script logic in `.svelte`
  files under 30 lines; no import leaving its surface; no shown copy over twelve words or explaining; no control named
  like the component beside it, since `Split.svelte` beside `split.svelte.ts` breaks type checking on Windows.

## Framework

`spec/` and `veil-tokens` are framework-free: Markdown, CSS custom properties and one TypeScript generator. `veil-ui`
and `eliv-web` are Svelte 5 (runes; logic in `.svelte.ts` controls). Another framework would reimplement `veil-ui`
against the same tokens and component map, and point the component-map test at the new package.

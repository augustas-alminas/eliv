# Web & Veil Guidelines

Applies to `web/` (`veil-tokens`, `veil-ui`, `veil-graph`, `architecture`, `eliv-web`, and `veil-specimen`).

## Package Roles

- `spec/` — Design system specification (`foundations/`, `component-map.md`, `anti-patterns.md`) and `tools/scales.ts` OKLCH generator.
- `packages/veil-tokens` — CSS custom properties (`--vl-*`), reset, bundled fonts (`OFL-*.txt`), and candidate registers.
- `packages/veil-ui` — Reusable Svelte 5 UI components (`.vl-*` classes, logic in `.svelte.ts` controls).
- `packages/veil-graph` — Optional Veil node-graph primitives and headless canvas engine (held to the same zero-literal, token, and architecture gates as `veil-ui`).
- `packages/architecture` — Workspace-wide architectural invariant tests.
- `apps/eliv-web` — ELIV Svelte 5 web workbench consuming `veil-tokens`, `veil-ui`, and `veil-graph`.
- `apps/veil-specimen` — Dev-only interactive component and graph specimen (`pnpm run specimen`).

## Hard Rules (Enforced by `pnpm run gate`)

- **Corepack:** Run `cd web` (`Set-Location web`) before running `pnpm` so Corepack selects the pinned `packageManager` version.
- **Tokens only in `veil-ui`:** Zero raw `px`, `ms`, or colour literals in `packages/veil-ui` CSS; every `var(--vl-*)` must exist in `veil-tokens` or be declared in the component.
- **Contrast:** Every text pair meets APCA floors and every control edge, focus ring, and mark meets WCAG 2.2 3:1 in both themes and every register (`veil-tokens` tests).
- **Reduced motion:** Every CSS `transition` and `animation` across the workspace must sit inside `@media (prefers-reduced-motion: no-preference)`.
- **File & function size:** `oxlint --type-aware --max-warnings 0` enforces `max-lines <= 400` and `max-lines-per-function <= 50`. Keep inline `<script>` logic in `.svelte` files concise (move stateful logic into `.svelte.ts` controls).
- **Surface boundaries:** No cross-surface relative imports inside apps — share helpers via `$core` or `veil-ui`. Keep unit tests in `src/tests/` importing via `$core`.
- **Windows case-safety:** Never pair `Foo.svelte` with `foo.svelte.ts` in the same folder (breaks case-insensitive Windows type checking).
- **Class ownership:** Each global CSS class has its base rules in a single stylesheet (`class-ownership.test.ts`).
- **Component map parity:** Every component folder in `packages/veil-ui/src/components/` must match `spec/component-map.md` in both directions.
- **Zero browser storage:** Apps never read or write `localStorage`, `sessionStorage`, `indexedDB`, or `document.cookie` (`browser-storage.test.ts`). Persist user preferences, workbench layout, and attention state through the Rust daemon API (`/api/preferences`, `/api/ui-state`, `/api/sessions/:id/ui-state`).
- **Drags over iframes:** Pane-width drags go through `startDragWidth` (`core/layout.ts`); while a pointer button is held, `trackPointerHeld` sets `<html data-pointer-held>` so preview iframes disable pointer events and never swallow drags.

## Verification

```sh
cd web
pnpm run fmt
pnpm run gate
```

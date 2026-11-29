# Desktop Screenshots Slot

The landing page currently renders a self-contained Veil workbench preview in `site/index.html` so it adapts natively to both Light and Dark Veil themes at any DPI.

When real desktop captures are ready, save them here as:

- `workbench-dark.png` (recommended: `2560x1440` or `1920x1080`, Veil Dark)
- `workbench-light.png` (recommended: `2560x1440` or `1920x1080`, Veil Light)

They can then be wired into `.stage-viewport` via a `<picture>` element with `prefers-color-scheme` / `[data-theme]` rules alongside or in place of the interactive workbench preview.

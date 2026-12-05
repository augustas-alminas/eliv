# Layout, shape and motion

## Space

A 4px grid: `space-half` 2, then 4, 8, 12, 16, 20, 24, 32, 40 and 56. A page's blocks stand on one rhythm. The page is
a grid with a 24px gap, so no block sets its own outer margin, and groups add 16 more between them.

## The frame

- **A sidebar of places beside one working column**, the composition of Discord's settings. The sidebar's head and the
  top bar share one height and one hairline.
- **Widths:** a reading page is 960px, a wide page (tables, list and detail) 1440px, a board takes the window. The
  page's 32px gutter and the top bar's padding are the same, so the crumbs stand over the title.
- **Below 1000px** the sidebar becomes a drawer over the page, and focus moves into it and back.
- **List and detail** split into two panes when there is room, and below 900px show one pane with a way back.

## Density

Pointer sizes by default: controls 32px (small 28), table rows 36, sidebar items 32, top bar 48. A coarse pointer
raises every control to 44px and fields to 16px text. Touch sizes are tested to be larger than pointer sizes, never
smaller.

## Shape

Square is the system's identity.

- **0px:** containers: panels, tables, logs, code, notices, cards, empty states.
- **2px:** controls and floating layers: buttons, fields, segments, tags, chips, key caps, menus, dialogs, toasts.
- **1px:** markers: status squares, step markers, timeline marks.
- **Never past 3px**, which the token test enforces. Nothing is a pill, a circle or a bubble, except the radio (a
  convention every reader knows) and graph data sockets in `veil-graph` (distinguishing value connections from square
  controls and chevron execution pins).

## Lines and elevation

Hairlines separate; boxes are rare, and a box never sits inside a box. Most things sit flat. A raised control (the
chosen segment) gets one hairline drop, `shadow-raise`. A floating layer (a menu, a popover, a dialog, the command
palette, a toast) gets one soft lift, `shadow-pop`, and a hairline; a tooltip sits on the inverse surface, as a toast
does. A floating layer placed beside its trigger flips to the other side when the window runs out, and keeps
`float-margin` from the window's edges.

A dashed edge means "put something here": a file drop while it waits for a file, an empty state, a placeholder. Once a
region holds what it waited for, its edge is solid.

## Scrollbars

Scrollbars stay out of the way until pointed at, without shifting content:

- **Geometry:** an 8px track (`--vl-scrollbar-size`) with a 2px transparent inset (`--vl-scrollbar-inset`), painting a
  sharp 4px square thumb with no stepper arrows and a transparent track.
- **Hover reveal:** on hover-capable pointers (`hover: hover`) outside `forced-colors`, the thumb is transparent at rest
  and appears when the pointer enters its scroll container (`--vl-line-strong`), stepping up to 3:1 (`--vl-line-control`)
  on thumb hover and `--vl-ink-3` while dragged. Track width never changes, so content never jumps.
- **No wasted gutter:** padded sidebars and lists reserve `scrollbar-gutter: stable` and subtract `--vl-scrollbar-size`
  from their `padding-inline-end` (gated under `@supports selector(::-webkit-scrollbar)`), so the 8px gutter acts as the
  right margin whether the container overflows or not.

## Motion

Short and plain: 100ms and 160ms on one ease-out curve, for hover, a drawer, a switch, a disclosure's chevron. Every
motion is declared inside `prefers-reduced-motion: no-preference`, so a reader who asked for stillness gets none;
the architecture test fails on a motion outside it. Loops (a spinner, a pulse, an indeterminate bar) exist only while
work is running.

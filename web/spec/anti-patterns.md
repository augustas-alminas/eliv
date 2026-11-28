# Anti-patterns

What Veil never does, each with the reason. Read before inventing anything.

- **Personifying software or vague status metaphors.** Never anthropomorphize services or processes. A daemon is running, stopped, or unreachable; a session is working, waiting, idle, or stopped (easily broken
  while writing, so `foundations/content.md` carries a check).
- **Everything bold.** Body text at 500 and labels at 600 lose the hierarchy. Body is 450, labels 500, and 600 is
  for titles only.
- **Uppercase, letter-spaced labels.** They read as shouting and slow scanning. Sentence case, in `caption` or
  `title-3`.
- **Grids of stat boxes.** A record is rows, or a key-value list, not tiles of figures.
- **Grey filled chips for every figure.** A figure belongs in its row, its table cell or a key-value list. A chip is
  for the rare figure that must stand beside a title, and it is a hairline, not a fill.
- **A box inside a box.** One frame per region. A notice inside a panel inside a card is three frames saying nothing.
- **Pills, circles and bubbles.** Square is the system's identity. Corners stop at 3px.
- **Colour alone.** Every state has a word, every diff line a sign, every log line its level.
- **Opacity on text.** It is measured nowhere: a key hint dimmed with opacity fell to Lc 40 in dark mode. Quiet text is
  a role (`ink-2`, `ink-3`), held by the readability test.
- **Mono for every number.** Counts, sizes and times are Plex Sans with tabular figures. Mono marks what is copied or
  matched: hashes, paths, commands, versions in tags.
- **A raw value in a component.** Every length, duration and colour is a token. `literals.test.ts` and
  `tokens.test.ts` fail on a raw px or ms, or on a token nothing defines.
- **Two primary buttons.** One act per view is the one the view is for.
- **"OK" and "Yes".** A button names its act: "Delete profile".
- **Motion without consent.** Every transition and animation sits under `prefers-reduced-motion: no-preference`.
- **A focus ring as a second box around a field, or a glow.** An outline drawn outside a field's own edge reads as two
  frames, and a soft halo around it reads as an awkward glow. A field shows
  focus on itself: its foot turns to the accent and thickens to 2px inside its box (`--vl-ring-field`). Buttons and
  other controls keep the offset ring, since they have no edge of their own to colour.
- **A mid-grey box around every field.** A full frame in the control's 3:1 grey reads dated in the light theme. A field is a pale frame (`--vl-field-edge`) whose foot
  alone carries the 3:1 (`--vl-field-foot`): light at rest, still plain to find, and hover darkens only the foot.
- **Flat outlined buttons, and a red slab for danger.** A secondary button is a raised surface (a light edge, a
  hairline drop), not a Bootstrap outline; a danger button is soft red words on a pale red ground. A filled red block
  shouts in a toolbar and reads dated.
- **An alert with a bar down its edge.** A framed box with a thick coloured rule is the old alert's shape. A notice is
  its tone's soft ground with the tone's icon, as the banner is; the law holds every ink on every tone's ground.
- **A dark knob on an off switch.** The knob is the moving part: light when off (white by day, the lightest grey at
  night, each at 3:1 on its track), with a drop, and fainter than any enabled knob when disabled.
- **An outlined switch.** A hairline track around a hairline knob reads like an old desktop form. The off track is a
  solid control grey, which carries the 3:1 by itself; on, it takes the accent. Nothing on a switch is outlined.
- **Tags in hairline boxes.** A grey frame around every version and kind reads dated and looks pressable. A tag sits
  on the neutral soft ground, the badge's pair, with only the faintest hairline so it holds on a well; the chip keeps
  its light frame and no fill, so the two stay apart.
- **A field whose focus depends on its state.** Focus is the accent foot on every field, valid or not: an invalid one
  keeps its red sides and takes the same foot, and hover never draws brighter than focus. Forced colours drop borders
  and shadows, so a transparent outline stands ready for the system to draw.
- **A busy button that loses its words.** Busy keeps its variant's ink, so a primary still reads on its fill; the
  spinner and the cursor say it is working.
- **Read-only drawn like disabled.** Two grey fills say the same thing about different states. Read-only is a filled
  well with no edge and full ink; disabled is a faint outline with faded ink.
- **Focus taken without cause.** A menu returns focus to its trigger only when focus was inside it; a click elsewhere
  keeps its own focus.
- **A narrow window as an afterthought.** Every component works at 320px, and touch sizes are 44px.

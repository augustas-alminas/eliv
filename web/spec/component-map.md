# Component map

Where the system's description meets `packages/veil-ui`. Each row is one folder under `src/components/`, and
`src/tests/component-map.test.ts` asserts the table in both directions: a component cannot appear that the system
never described, and a described component cannot lose its code. A component that retires leaves the table in the
commit that deletes it.

| Component         | Family     | What it is for                                                                                                             |
| ----------------- | ---------- | -------------------------------------------------------------------------------------------------------------------------- |
| `app-frame`       | frame      | the sidebar beside the working column; a drawer below 1000px, with focus moved into it                                     |
| `activity-rail`   | frame      | a vertical icon strip beside a collapsible, resizable tool pane on the left or right edge                                  |
| `nav`             | frame      | the sidebar: the app's mark and name, its places in lists, its own state at the foot                                       |
| `top-bar`         | frame      | where you are (crumbs), and the view's own controls                                                                        |
| `page`            | frame      | a page's width and the one rhythm its blocks stand on                                                                      |
| `page-head`       | structure  | a page's title, what it is for, and its primary act                                                                        |
| `detail-head`     | structure  | one record's title, meta and acts in a detail pane                                                                         |
| `section-title`   | structure  | a section inside a long page                                                                                               |
| `group`           | structure  | a heading over rows that belong together                                                                                   |
| `toolbar`         | structure  | search and filters over a table or list, its acts at the end                                                               |
| `pagination`      | structure  | where a long set is ("1–50 of 312"), the steps through it, and the page size                                               |
| `action-bar`      | structure  | a view's deciding acts in one row, the main one last                                                                       |
| `tabs`            | structure  | a page's own views, switched in place                                                                                      |
| `split`           | structure  | list and detail: two panes from `TWO_PANES` wide, one with a way back when narrower                                        |
| `disclosure`      | structure  | exact figures and long output folded behind a summary                                                                      |
| `layout`          | structure  | Stack and Cluster, the two spacing primitives                                                                              |
| `button`          | action     | primary, secondary, ghost and danger acts, with an icon, a key hint, a busy state                                          |
| `menu`            | action     | a short list of acts behind a trigger, over the native popover                                                             |
| `context-menu`    | action     | a pointer-anchored list of acts over the native popover, flipped inside the window                                         |
| `popover`         | action     | an anchored card behind a trigger for content that is not acts: a filter panel                                             |
| `hover-card`      | status     | one shared top-layer floating card for rich hover previews beside dense list items and controls                            |
| `copy-button`     | action     | copies a value and says it did, aloud too                                                                                  |
| `kbd`             | action     | a key cap: a hint for the keyboard, never the only way                                                                     |
| `command`         | action     | a command to copy and run, exactly as typed                                                                                |
| `command-palette` | action     | every command behind one search, opened with Ctrl K or ⌘ K                                                                 |
| `field`           | input      | a label, a hint and an error, wired to their control by id                                                                 |
| `input`           | input      | a single-line value, sans or mono                                                                                          |
| `select`          | input      | one choice from a native list                                                                                              |
| `textarea`        | input      | a paragraph                                                                                                                |
| `search`          | input      | a search field with the key that reaches it                                                                                |
| `slider`          | input      | an amount along a range, its value read out beside the track                                                               |
| `number-input`    | input      | a figure with its unit and square steps that keep it in bounds                                                             |
| `switch`          | input      | a setting that applies at once                                                                                             |
| `checkbox`        | input      | a checkbox or a radio, part of a form that is saved                                                                        |
| `segmented`       | input      | a few exclusive views or modes                                                                                             |
| `theme-choice`    | input      | light, auto or dark, remembered when the browser allows it                                                                 |
| `file-drop`       | input      | one file or many, or a folder's, dropped or chosen and checked against a type; the one dashed control                      |
| `status`          | status     | a state as a mark and a word                                                                                               |
| `spinner`         | status     | a compact 2×2 stepping grid for work in flight, in current ink or a semantic tone                                          |
| `badge`           | status     | a count beside a place                                                                                                     |
| `tag`             | status     | a version, an identifier or a kind                                                                                         |
| `chip`            | status     | one figure and its name, said once                                                                                         |
| `notice`          | status     | a problem or a fact where it applies, with its fix; announced as it arrives, not on a later visit                          |
| `banner`          | status     | a state the whole app is in, under the top bar, for as long as it lasts                                                    |
| `toast`           | status     | a short confirmation of something already done, with at most one act                                                       |
| `tooltip`         | status     | a few words behind an icon button, a shortened value or a relative time                                                    |
| `progress`        | status     | how far work has got, or that it runs with no known end                                                                    |
| `meter`           | status     | a measured amount against its capacity                                                                                     |
| `skeleton`        | status     | the shape of a region still loading                                                                                        |
| `placeholder`     | status     | grey lines where a region's words will go                                                                                  |
| `empty`           | status     | what is empty, why, and how it fills                                                                                       |
| `dialog`          | status     | a confirmation: the question, what happens, the answers                                                                    |
| `table`           | data       | records compared across columns: sortable, selectable, folding when narrow                                                 |
| `selection-bar`   | data       | the count, the bulk acts and a way to clear, over a table while rows are chosen                                            |
| `key-value`       | data       | one record's facts                                                                                                         |
| `hash`            | data       | a commit hash or digest, grouped by four, copied whole                                                                     |
| `code`            | data       | code or output exactly as printed                                                                                          |
| `json-tree`       | data       | a JSON value as a tree of disclosures: a config payload, a session record                                                  |
| `log`             | data       | time, level, source and message in fixed columns                                                                           |
| `log-viewer`      | data       | a log searched, filtered by level, wrapped or not, following its newest line                                               |
| `diff`            | data       | a unified diff, never colour alone                                                                                         |
| `time`            | data       | a date or a time, exact, as a day, or relative with the exact value behind it                                              |
| `delta`           | data       | a figure's change, signed and marked; whether it is better is never colour alone                                           |
| `sparkline`       | data       | a series' shape at the size of a word, its range said in words                                                             |
| `bars`            | data       | a few labelled values compared by length from one zero                                                                     |
| `columns`         | data       | one figure for each day or build, compared by height from one zero; a cursor reads one column at a time                    |
| `line-chart`      | data       | a few series over builds or days, each named at its end and told apart by its dash; a cursor reads every series at a point |
| `matrix`          | data       | one figure across two dimensions, every cell written, its fill saying size in five steps                                   |
| `tree`            | data       | a hierarchy opened as it is read: a workspace's files, a project's artifacts                                               |
| `row`             | record     | words at the start, the control at the end: the unit of a settings page                                                    |
| `sub-rows`        | record     | a record's parts, in aligned columns under it                                                                              |
| `identity`        | record     | a project, a profile or a session as an icon, a name and a line of facts                                                   |
| `steps`           | record     | a pipeline or a procedure, numbered, with each step's outcome                                                              |
| `timeline`        | record     | events in order, newest first                                                                                              |
| `turns`           | record     | a transcript in numbered turns                                                                                             |
| `compare`         | record     | two panes compared side by side, with a radio choice between them                                                          |
| `display`         | record     | a prominent standalone figure or heading value                                                                             |
| `media`           | record     | where a preview image, diagram or screenshot sits, at its aspect ratio                                                     |
| `prose`           | content    | long-form reading: reference docs, specifications                                                                          |
| `docs`            | content    | a document beside an outline of its sections                                                                               |
| `icon`            | foundation | the system's 67 glyphs                                                                                                     |

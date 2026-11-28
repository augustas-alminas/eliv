<script module lang="ts">
  export interface MatrixAxis {
    /** What `value` is asked with. */
    readonly key: string;
    /** As shown: "linux", "release". */
    readonly label: string;
  }
</script>

<script lang="ts">
  import { figure, withUnit, type Unit } from '../../core/figure/figure';
  import { levels, matrixKey, span } from './level';
  import './matrix.css';

  let {
    caption,
    rows,
    columns,
    value,
    corner,
    unit,
    better = 'none',
    marked,
    range,
    mono = false,
    missing = 'not run',
    format = figure,
  }: {
    /** What the matrix holds, unit included, for a screen reader: "Build time in seconds by target and profile". */
    caption: string;
    rows: readonly MatrixAxis[];
    columns: readonly MatrixAxis[];
    /** A cell's figure, or undefined where there is none. */
    value: (row: string, column: string) => number | undefined;
    /** What the rows are: "Target". */
    corner?: string;
    /** Said in the key: "s". */
    unit?: Unit;
    /** Which way is better, said in the key; the fill only ever says size. */
    better?: 'up' | 'down' | 'none';
    /** The one cell the comparison is about, framed, and what it is: "current build". */
    marked?: { readonly row: string; readonly column: string; readonly note: string };
    /** A fixed span for the fill, when several matrices must compare; otherwise the lowest and highest figure. */
    range?: readonly [number, number];
    /** The axis labels are identifiers. */
    mono?: boolean;
    /** What an empty cell means. */
    missing?: string;
    format?: (value: number) => string;
  } = $props();

  const grid = $derived(rows.map((row) => columns.map((column) => value(row.key, column.key))));
  const steps = $derived.by(() => {
    const flat = levels(grid.flat(), range);
    return rows.map((_, at) => flat.slice(at * columns.length, (at + 1) * columns.length));
  });
  const ends = $derived(span(grid.flat(), range));
  const said = (figureOf: number): string => withUnit(figureOf, format(figureOf), unit);
  const verdict = $derived(better === 'up' ? 'higher is better' : better === 'down' ? 'lower is better' : undefined);
  const empty = $derived(range === undefined && grid.every((line) => line.every((cell) => cell === undefined)));
  const key = $derived(
    matrixKey({ span: empty ? undefined : [said(ends[0]), said(ends[1])], verdict, note: marked?.note }),
  );
  const isMarked = (row: string, column: string): boolean => marked?.row === row && marked.column === column;
  // A matrix wider than its column scrolls, and then the keyboard must reach it too.
  let [room, needed] = $state([0, 0]);
  const scrolls = $derived(needed > room);
</script>

<figure class="vl-matrix">
  <!-- A matrix that scrolls sideways is a region the keyboard must reach to scroll; it takes the stop only then. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="vl-matrix-wrap"
    role={scrolls ? 'region' : undefined}
    aria-label={scrolls ? caption : undefined}
    tabindex={scrolls ? 0 : undefined}
    bind:clientWidth={room}
  >
    <table class="vl-matrix-table" data-mono={mono ? '' : undefined} bind:offsetWidth={needed}>
      <caption class="vl-matrix-said">{caption}</caption>
      <thead>
        <tr>
          {#if corner === undefined}<td class="vl-matrix-corner"></td>{:else}<th class="vl-matrix-corner" scope="col"
              >{corner}</th
            >{/if}
          {#each columns as column (column.key)}
            <th scope="col">{column.label}</th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each rows as row, at (row.key)}
          <tr>
            <th scope="row">{row.label}</th>
            {#each columns as column, place (column.key)}
              {@const cell = grid[at]?.[place]}
              <td data-step={steps[at]?.[place]} data-marked={isMarked(row.key, column.key) ? '' : undefined}>
                {#if cell === undefined}
                  <span class="vl-matrix-none" aria-hidden="true">—</span><span class="vl-matrix-said"
                    >{missing}{#if isMarked(row.key, column.key)}, {marked?.note}{/if}</span
                  >
                {:else}
                  {format(cell)}{#if isMarked(row.key, column.key)}<span class="vl-matrix-said">, {marked?.note}</span
                    >{/if}
                {/if}
              </td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
  <figcaption class="vl-matrix-key">
    <span class="vl-matrix-ramp" aria-hidden="true">
      {#each [1, 2, 3, 4, 5] as step (step)}<span data-step={step}></span>{/each}
    </span>
    <span>{key}</span>
  </figcaption>
</figure>

<script module lang="ts">
  export type { Column, ColumnGroup } from './columns';
</script>

<script lang="ts" generics="T">
  import type { Snippet } from 'svelte';
  import { nextSort, sorted, type SortState } from '../../core/sort/sort';
  import { Checkbox } from '../checkbox';
  import { Icon } from '../icon';
  import type { Column, ColumnGroup } from './columns';
  import type { TableSelection } from './selection.svelte';
  import './data-table.css';

  let {
    caption,
    rows,
    columns,
    rowKey,
    cell,
    sort = $bindable(null),
    groups,
    selected,
    stack = false,
    baseline = false,
    pinFirst = false,
    height,
    selection,
    rowName,
  }: {
    /** What the table holds, for a screen reader. */
    caption: string;
    rows: readonly T[];
    columns: readonly Column<T>[];
    rowKey: (row: T) => string;
    /** Renders one cell: `cell(row, column)`. */
    cell: Snippet<[T, Column<T>]>;
    sort?: SortState | null;
    groups?: readonly ColumnGroup[];
    /** The key of the row the detail beside the table shows. */
    selected?: string;
    /** Narrow, each row becomes a labelled record instead of a scrolling line. */
    stack?: boolean;
    /** Two-line rows read on their first line. */
    baseline?: boolean;
    /** The first column stays as the table scrolls sideways. */
    pinFirst?: boolean;
    /** A bounded height ("60vh") for a long table: it scrolls inside itself and its head stays in view. */
    height?: string;
    /** Rows chosen for a bulk act: a checkbox leads each row, and one in the head chooses every shown row. */
    selection?: TableSelection;
    /** A row's name for its checkbox: "Select Build 1.2.0". */
    rowName?: (row: T) => string;
  } = $props();

  const shown = $derived(sorted(rows, sort, columns.find((column) => column.key === sort?.key)?.sort));
  const flag = (on: boolean | undefined): '' | undefined => (on === true ? '' : undefined);
  const keys = $derived(shown.map((row) => rowKey(row)));
  // A table that scrolls inside itself, down or across, must be reachable by the keyboard too.
  let [roomHeight, roomWidth, neededHeight, neededWidth] = $state([0, 0, 0, 0]);
  const scrolls = $derived(neededHeight > roomHeight + 1 || neededWidth > roomWidth + 1);
</script>

<!-- A focusable region is the scroll container's pattern; Svelte's check reads the role as one that takes no focus. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  class="vl-table-wrap"
  data-bounded={flag(height !== undefined)}
  style:--vl-table-height={height}
  role={scrolls ? 'region' : undefined}
  aria-label={scrolls ? caption : undefined}
  tabindex={scrolls ? 0 : undefined}
  bind:clientHeight={roomHeight}
  bind:clientWidth={roomWidth}
>
  <table
    class="vl-table"
    data-stack={flag(stack)}
    data-baseline={flag(baseline)}
    data-pin-first={flag(pinFirst)}
    bind:clientHeight={neededHeight}
    bind:clientWidth={neededWidth}
  >
    <caption class="vl-table-caption">{caption}</caption>
    <thead>
      {#if groups !== undefined}
        <tr class="vl-table-groups">
          {#each groups as group, index (index)}
            <th colspan={group.span} data-group-start={flag(index > 0)}>
              {group.label}{#if group.note !== undefined}<span class="vl-table-group-note">{group.note}</span>{/if}
            </th>
          {/each}
        </tr>
      {/if}
      <tr>
        {#if selection !== undefined}
          <th class="vl-table-choose" scope="col">
            <Checkbox
              label="Select every shown row"
              checked={selection.all(keys)}
              indeterminate={selection.some(keys)}
              onchange={() => selection.toggleAll(keys)}
            />
          </th>
        {/if}
        {#each columns as column (column.key)}
          <th
            class={column.class}
            scope="col"
            data-num={flag(column.num)}
            data-hide-narrow={flag(column.hideNarrow)}
            data-group-start={flag(column.groupStart)}
            aria-sort={column.sort === undefined ? undefined : sort?.key === column.key ? sort.direction : 'none'}
          >
            {#if column.sort === undefined}
              {column.label}
            {:else}
              <button class="vl-table-sort" type="button" onclick={() => (sort = nextSort(sort, column.key))}>
                {column.label}
                <span class="vl-table-sort-mark" data-active={flag(sort?.key === column.key)}>
                  <Icon name={sort?.key !== column.key ? 'sort' : sort.direction === 'ascending' ? 'chevron-up' : 'chevron-down'} />
                </span>
              </button>
            {/if}
          </th>
        {/each}
      </tr>
    </thead>
    <tbody>
      {#each shown as row (rowKey(row))}
        <tr
          aria-current={selected !== undefined && selected === rowKey(row) ? 'true' : undefined}
          data-chosen={flag(selection?.has(rowKey(row)))}
        >
          {#if selection !== undefined}
            <td class="vl-table-choose">
              <Checkbox
                label={rowName === undefined ? `Select ${rowKey(row)}` : rowName(row)}
                checked={selection.has(rowKey(row))}
                onchange={() => selection.toggle(rowKey(row))}
              />
            </td>
          {/if}
          {#each columns as column, index (column.key)}
            <td
              class={column.class}
              data-num={flag(column.num)}
              data-mono={flag(column.mono)}
              data-fit={flag(column.fit)}
              data-nowrap={flag(column.nowrap)}
              data-hide-narrow={flag(column.hideNarrow)}
              data-group-start={flag(column.groupStart)}
              data-label={stack && index > 0 ? column.label : undefined}
            >
              {@render cell(row, column)}
            </td>
          {/each}
        </tr>
      {/each}
    </tbody>
  </table>
</div>

<script lang="ts">
  import { Button } from '../button';
  import { Select } from '../select';
  import { rangeLabel, span } from './pages';
  import { PagesControl } from './pagination-control.svelte';
  import './pagination.css';

  let {
    total,
    page = $bindable(1),
    size = $bindable(50),
    sizes = [25, 50, 100],
    label,
    onchange,
  }: {
    /** Every row there is, on all pages. */
    total: number;
    /** From 1. */
    page?: number;
    size?: number;
    sizes?: readonly number[];
    /** What is paged, for a screen reader: "Pages of test runs". */
    label: string;
    /** After a step or a new size, for a view that fetches its rows. */
    onchange?: (page: number, size: number) => void;
  } = $props();

  const id = $props.id();
  const shown = $derived(span(page, size, total));
  const options = $derived(sizes.map((value) => ({ value: String(value), label: String(value) })));
  const pages = new PagesControl(
    () => ({ page, size, total }),
    (next, perPage) => {
      page = next;
      size = perPage;
      onchange?.(next, perPage);
    },
  );
</script>

<nav class="vl-pages" aria-label={label}>
  <span class="vl-pages-size">
    <label class="vl-pages-size-label" for={`${id}-size`}>Rows per page</label>
    <Select
      fit
      value={String(size)}
      {options}
      wiring={{ id: `${id}-size`, describedBy: undefined, invalid: false }}
      onchange={(value) => pages.resize(Number(value))}
    />
  </span>
  <span class="vl-pages-range" aria-live="polite">{rangeLabel(shown, total)}</span>
  <span class="vl-pages-steps" bind:this={pages.steps}>
    <Button icon="chevron-left" label="Previous page" disabled={page <= 1} onclick={() => pages.go(page - 1)} />
    <Button icon="chevron-right" label="Next page" disabled={page >= shown.pages} onclick={() => pages.go(page + 1)} />
  </span>
</nav>

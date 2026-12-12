<script lang="ts">
  import type { Snippet } from 'svelte';
  import './row.css';

  let {
    title,
    desc,
    aside,
    description,
    lead,
    control,
    trail,
    body,
  }: {
    title: string;
    /** One plain sentence under the title. */
    desc?: string | undefined;
    /** Tags or a state after the title. */
    aside?: Snippet | undefined;
    /** A richer description than one sentence. */
    description?: Snippet;
    /** An identity or an icon before the words. */
    lead?: Snippet;
    /** The row's control, at its end: a switch, a button. It is handed the title's id to name itself by
     * (`labelledby`), so a switch's name is the row's own words. */
    control?: Snippet<[string]>;
    /** Trailing columns that line up across rows (set their widths on Rows). */
    trail?: Snippet;
    /** A full-width part under the row: a disclosure, a nested list. */
    body?: Snippet;
  } = $props();

  const titleId = $props.id();
  const hasDesc = $derived(desc !== undefined || description !== undefined);
</script>

<li class="vl-row" data-desc={hasDesc ? '' : undefined}>
  {#if lead !== undefined}<div class="vl-row-lead">{@render lead()}</div>{/if}
  <div class="vl-row-main">
    <div class="vl-row-title"><span id={titleId}>{title}</span>{#if aside !== undefined}{@render aside()}{/if}</div>
    {#if desc !== undefined}<div class="vl-row-desc">{desc}</div>{/if}
    {#if description !== undefined}<div class="vl-row-desc">{@render description()}</div>{/if}
  </div>
  {#if control !== undefined}<div class="vl-row-control">{@render control(titleId)}</div>{/if}
  {#if trail !== undefined}<div class="vl-row-trail">{@render trail()}</div>{/if}
  {#if body !== undefined}<div class="vl-row-body">{@render body()}</div>{/if}
</li>

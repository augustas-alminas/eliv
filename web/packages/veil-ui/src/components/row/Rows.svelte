<script lang="ts">
  import type { Snippet } from 'svelte';
  import './rows.css';

  let {
    trail,
    children,
  }: {
    /** The widths of the rows' trailing columns ("8rem 5.5rem 5rem"), so a state, a commit and a time line up down the
     * list and across lists that share them. */
    trail?: string;
    children: Snippet;
  } = $props();
</script>

<ul class="vl-rows" style:--vl-row-trail={trail}>{@render children()}</ul>

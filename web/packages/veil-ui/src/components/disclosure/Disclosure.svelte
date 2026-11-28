<script lang="ts">
  import type { Snippet } from 'svelte';
  import { Icon } from '../icon';
  import './disclosure.css';

  let {
    summary,
    open = $bindable(false),
    children,
  }: {
    /** What is folded: "Exact figures", "Run output". */
    summary: string;
    open?: boolean;
    children: Snippet;
  } = $props();
</script>

<details class="vl-disclosure" bind:open>
  <summary class="vl-disclosure-summary"><Icon name="chevron-right" />{summary}</summary>
  <div class="vl-disclosure-body">{@render children()}</div>
</details>

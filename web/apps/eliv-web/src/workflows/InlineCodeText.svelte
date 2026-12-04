<script lang="ts">
  import { splitInlineCode } from '$core';

  let { text }: { text: string } = $props();

  const runs = $derived(splitInlineCode(text));
</script>

{#each runs as run, idx (idx)}{#if run.code}<code class="eliv-wf-inline-code">{run.text}</code>{:else}{run.text}{/if}{/each}

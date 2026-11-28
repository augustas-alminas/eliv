<script lang="ts">
  import { Notice } from 'veil-ui';
  import { highlightCodeLines } from './highlight';

  let {
    content,
    language,
    activeLine,
    jumpSeq,
    truncated,
    wrap = false,
  }: {
    content: string;
    language: string | null;
    activeLine: number | null;
    jumpSeq: number;
    truncated: boolean;
    wrap?: boolean;
  } = $props();

  let host = $state<HTMLElement>();

  const lines = $derived(highlightCodeLines(content, language));

  $effect(() => {
    const targetLine = activeLine;
    const container = host;
    void jumpSeq;
    void lines.length;
    if (targetLine === null || container === undefined) return;
    requestAnimationFrame(() => {
      const row = container.querySelector<HTMLElement>(`[data-line="${String(targetLine)}"]`);
      row?.scrollIntoView({ block: 'center' });
    });
  });
</script>

<div class="eliv-pv-code-wrap">
  {#if truncated}
    <div class="eliv-pv-banner">
      <Notice tone="warn" title="Truncated at 2 MiB">Open in editor to inspect the complete file.</Notice>
    </div>
  {/if}

  <div class="eliv-pv-code-scroll" bind:this={host} data-wrap={wrap ? '' : undefined}>
    <div class="eliv-pv-code-grid" role="region" aria-label="Source code">
      {#each lines as html, idx (idx)}
        {@const lineNo = idx + 1}
        <div class="eliv-pv-code-row" data-line={lineNo} data-highlight={activeLine === lineNo ? '' : undefined}>
          <span class="eliv-pv-gutter" aria-hidden="true">{lineNo}</span>
          <span class="eliv-pv-code-text hljs">{@html html || ' '}</span>
        </div>
      {/each}
    </div>
  </div>
</div>

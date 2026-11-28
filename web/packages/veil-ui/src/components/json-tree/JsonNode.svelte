<script lang="ts">
  import JsonNode from './JsonNode.svelte';
  import { readNode } from './json-node';

  let { name, value, depth, open }: { name: string; value: unknown; depth: number; open: number } = $props();

  const node = $derived(readNode(value));
</script>

{#if node.kind === 'leaf'}
  <div class="vl-json-row">
    <span class="vl-json-key">{name}</span><span class="vl-json-value" data-type={node.type}>{node.text}</span>
  </div>
{:else}
  <details class="vl-json-branch" open={depth < open}>
    <summary class="vl-json-row vl-json-summary">
      <span class="vl-json-key">{name}</span><span class="vl-json-count">{node.type === 'array' ? '[ ]' : '{ }'} {node.summary}</span>
    </summary>
    <div class="vl-json-children">
      {#each node.entries as [key, child] (key)}
        <JsonNode name={key} value={child} depth={depth + 1} {open} />
      {/each}
    </div>
  </details>
{/if}

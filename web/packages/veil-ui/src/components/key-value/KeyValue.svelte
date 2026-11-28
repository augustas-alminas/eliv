<script module lang="ts">
  export interface Entry {
    readonly key: string;
    readonly value: string;
    /** An identifier, a path or a hash. */
    readonly mono?: boolean;
  }
</script>

<script lang="ts">
  import './key-value.css';

  let { entries }: { entries: readonly Entry[] } = $props();
</script>

<dl class="vl-kv">
  {#each entries as entry (entry.key)}
    <dt class="vl-kv-key">{entry.key}</dt>
    <dd class="vl-kv-value" data-mono={entry.mono === true ? '' : undefined}>{entry.value}</dd>
  {/each}
</dl>

<script lang="ts">
  import JsonNode from './JsonNode.svelte';
  import './json-tree.css';

  let {
    value,
    label,
    open = 1,
  }: {
    /** Any JSON value: a config payload, a session record. */
    value: unknown;
    /** What it is: "config.json". */
    label: string;
    /** How many levels start open. */
    open?: number;
  } = $props();
</script>

<!-- A JSON tree: keys in mono, every branch a disclosure saying what it holds, strings keeping their quotes. -->
<div class="vl-json" role="group" aria-label={label}>
  <JsonNode name={label} {value} depth={0} {open} />
</div>

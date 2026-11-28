<script lang="ts">
  import './kbd.css';

  let {
    keys,
  }: {
    /** One key per entry, shown as separate caps: ['Ctrl', 'K']. */
    keys: readonly string[];
  } = $props();
</script>

<span class="vl-kbd-set">
  {#each keys as key, index (index)}<kbd class="vl-kbd">{key}</kbd>{/each}
</span>

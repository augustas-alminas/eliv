<script lang="ts">
  import { Icon } from 'veil-ui';
  import './compacted-mark.css';

  let {
    label,
  }: {
    /** Named when the mark stands alone (a session card); silent beside the word "Compacted". */
    label?: string;
  } = $props();
</script>

<span class="eliv-cmark" title={label}>
  {#if label === undefined}
    <Icon name="fold" />
  {:else}
    <Icon name="fold" {label} />
  {/if}
</span>

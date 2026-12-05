<script lang="ts">
  import type { Snippet } from 'svelte';
  import './graph-field.css';

  let {
    label,
    stacked = false,
    children,
  }: {
    label: string;
    /** Place the label above the control for multiline inputs. */
    stacked?: boolean;
    children: Snippet;
  } = $props();
</script>

<div class="vl-g-field" data-stacked={stacked ? '' : undefined}>
  <span class="vl-g-field-label" title={label}>{label}</span>
  <div class="vl-g-field-control">{@render children()}</div>
</div>

<script lang="ts">
  import './display.css';

  let {
    value,
    label,
  }: {
    /** A prominent standalone figure: a version, a counter. */
    value: string;
    /** "Active sessions" */
    label: string;
  } = $props();
</script>

<div class="vl-display">
  <span class="vl-display-label">{label}</span>
  <span class="vl-display-value">{value}</span>
</div>

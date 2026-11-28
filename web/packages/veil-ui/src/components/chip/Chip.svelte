<script lang="ts">
  import './chip.css';

  let {
    label,
    value,
  }: {
    label: string;
    /** The figure, set in mono. */
    value: string;
  } = $props();
</script>

<span class="vl-chip">{label} <span class="vl-chip-value">{value}</span></span>
